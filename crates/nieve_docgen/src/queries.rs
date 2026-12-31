use nieve_session::{
    DiagnosticReport, HostPackageSource, PackageData, PackageKind, Session, Snapshot, SourceFile,
    VfsPath,
};
use psychoscript::{Failure, HostFunction, HostValue, Limits, Runtime};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct Scope {
    snapshot: Snapshot,
    root: PathBuf,
    package: PackageData,
    file: Option<SourceFile>,
    manifest: SourceFile,
}

impl Scope {
    fn declaration(&self, name: &str) -> Result<Value, String> {
        let entries = self
            .snapshot
            .callable_declarations(
                self.package,
                self.file.ok_or(
                    "declaration() requires src/main.nv, src/lib.nv or a single source module",
                )?,
                Some(name),
            )
            .map_err(|_| "lookup cancelled")?;
        let entry = entries
            .first()
            .ok_or_else(|| format!("No callable named {name} in the example scope"))?;
        let source = self.snapshot.source_text(entry.file);
        let offset = entry.declaration.span.start;
        let line = 1 + source[..offset].matches('\n').count();
        let file_path = self.snapshot.path(entry.file).as_path();
        let path = self
            .snapshot
            .bundled_source(entry.file)
            .map(|src| format!("nv/{}", src.relative_path))
            .unwrap_or_else(|| {
                file_path
                    .strip_prefix(&self.root)
                    .unwrap_or(file_path)
                    .display()
                    .to_string()
            });
        let signature = entry
            .declaration
            .signature
            .lines()
            .skip_while(|s| s.starts_with("///") || s.starts_with("#["))
            .collect::<Vec<_>>()
            .join("\n");
        Ok(json!({"name":name,"signature":signature,"source":format!("{path}:{line}")}))
    }
    fn files(&self) -> Result<Value, String> {
        let mut files = Vec::new();
        for issue in self
            .snapshot
            .project_diagnostics(self.package)
            .map_err(|_| "project cancelled")?
        {
            if !issue.diagnostic.is_warning() {
                return Err(issue.diagnostic.message);
            }
        }
        for &file in self
            .snapshot
            .package_files(self.package)
            .iter()
            .chain([&self.manifest])
        {
            let path = self.snapshot.path(file).as_path();
            let name = path
                .strip_prefix(&self.root)
                .map_err(error)?
                .display()
                .to_string();
            let mut messages = vec![];
            if let Some(report) = self
                .snapshot
                .diagnostic_report(self.package, file)
                .map_err(|_| "check cancelled")?
            {
                for issue in report.reported {
                    if !issue.is_warning() {
                        return Err(format!("{name}: {} {}", issue.code, issue.message));
                    }
                    messages.push(issue.message);
                }
                for issue in report.expected {
                    let (line, column) =
                        super::source::position(self.snapshot.source_text(file), issue.span.start);
                    messages.push(format!(
                        "{name}:{line}:{column} `{}` {}",
                        issue.code, issue.message
                    ));
                }
            }
            files.push(
                json!({"name":name,"code":self.snapshot.source_text(file),"diagnostics":messages}),
            );
        }
        Ok(json!(files))
    }
}

pub fn check_inline(code: &str) -> Result<DiagnosticReport, String> {
    let mut session = Session::new();
    let root = std::env::current_dir().map_err(error)?.join(".inline");
    let file = session.set_file_text(
        VfsPath::new(&root.join("example.nv")).map_err(error)?,
        code.into(),
    );
    let package = session.set_package(
        VfsPath::new(&root).map_err(error)?,
        PackageKind::Detached,
        None,
        vec![file],
    );
    let snap = session.snapshot();
    snap.diagnostic_report(package, file)
        .map_err(|_| "inline check cancelled")?
        .ok_or_else(|| "inline example missing from analysis".to_owned())
}

pub fn runtime(root: &std::path::Path, hosts: Vec<HostPackageSource>) -> Result<Runtime, String> {
    let mut session = Session::new();
    let root = root.canonicalize().map_err(error)?;
    let package = session.load_package(&root).map_err(error)?;
    let owner = session.copo_name(package);
    let snapshot = session.snapshot();
    let modules = snapshot.package_files(package);
    let file = ["src/main.nv", "src/lib.nv"]
        .iter()
        .find_map(|entry| {
            modules
                .iter()
                .copied()
                .find(|&file| snapshot.path(file).as_path() == root.join(entry))
        })
        .or_else(|| match modules {
            [only] => Some(*only),
            _ => None,
        });
    drop(snapshot);
    let manifest = session.load_file(&root.join("copo.nv")).map_err(error)?;
    session.set_host_api(hosts).map_err(error)?;
    let scope = Scope {
        root,
        package,
        file,
        manifest,
        snapshot: session.snapshot(),
    };
    let project = scope.files()?;
    let project_name = scope
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid project name")?
        .to_owned();
    let shared = Arc::new(Mutex::new(scope));
    Ok(Runtime::make()
        .globals(move |_| {
            let project = project.clone();
            let project_name = project_name.clone();
            let owner = owner.clone();
            let scope = shared.clone();
            let files = HostFunction::new(move |args, _| -> psychoscript::HostResult {
                if args
                    .first()
                    .and_then(HostValue::as_str)
                    .is_some_and(|name| name == project_name || name == owner)
                {
                    Ok(HostValue::from_json(&project))
                } else {
                    Err(Failure::new("Project", "Unknown documentation package").into())
                }
            });
            let lookup = HostFunction::new(move |args, _| -> psychoscript::HostResult {
                let name = args.first().and_then(HostValue::as_str).unwrap_or("");
                scope
                    .lock()
                    .unwrap()
                    .declaration(name)
                    .map(|data| HostValue::from_json(&data))
                    .map_err(|e| Failure::new("Lookup", e).into())
            });
            [(
                "Docs",
                HostValue::object([("files", files.into()), ("declaration", lookup.into())]),
            )]
        })
        .modules([("nieve:docs", "Docs")])
        .limits(Limits {
            timeout_ms: Some(5000),
            max_steps: Some(50000),
            max_output_bytes: Some(128 * 1024),
            ..Default::default()
        }))
}
