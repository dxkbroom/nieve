use std::path::PathBuf;

use nieve_analysis::Package;
use nieve_session::{HostPackageSource, Session};
use serde_json::json;

use crate::report::documentation::{self, Format};

/// Read callable declarations visible from a source file, including overloads
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve docs lookup copos/nv/docs/reference/try/src/main.nv read",
    help = "Read a local function"
))]
pub(super) struct Lookup {
    /// Source file defining the lookup scope
    file: PathBuf,
    /// Callable name. Omit to list declarations in the file
    name: Option<String>,
}

impl Lookup {
    pub(super) fn run(self, format: Format) -> Result<(), String> {
        let path = self
            .file
            .canonicalize()
            .map_err(|e| format!("{}: {e}", self.file.display()))?;
        if !path.is_file() {
            return Err(format!("{} is not a source file", path.display()));
        }
        let directory = path.parent().unwrap();
        let mut session = Session::new();
        let package = match Package::for_source_directory(directory).map_err(|e| e.to_string())? {
            Some(root) => {
                let package = session
                    .load_package(root.root())
                    .map_err(|e| e.to_string())?;
                session
                    .include_files(package, std::slice::from_ref(&path))
                    .map_err(|e| e.to_string())?;
                session
                    .set_package_host_api(package, HostPackageSource::read_configured(root.root())?)
                    .map_err(|e| e.to_string())?;
                package
            }
            None => session
                .load_detached(directory, std::slice::from_ref(&path))
                .map_err(|e| e.to_string())?,
        };
        let file = session.load_file(&path).map_err(|e| e.to_string())?;
        let snapshot = session.snapshot();
        let entries = snapshot
            .callable_declarations(package, file, self.name.as_deref())
            .map_err(|_| "lookup cancelled")?;
        if entries.is_empty()
            && let Some(name) = self.name
        {
            return Err(format!(
                "No callable named {name} visible from {}",
                path.display()
            ));
        }
        let mut declarations = Vec::new();
        let mut markdown = String::new();
        for entry in entries {
            let source = snapshot.source_text(entry.file);
            let line = source[..entry.declaration.span.start].matches('\n').count() + 1;
            let path = snapshot.bundled_source(entry.file).map_or_else(
                || snapshot.path(entry.file).as_path().display().to_string(),
                |source| format!("nv/{}", source.relative_path),
            );
            let signature = entry.declaration.signature;
            let fence = "`".repeat(
                signature
                    .split(|c| c != '`')
                    .map(str::len)
                    .max()
                    .unwrap_or(0)
                    .max(2)
                    + 1,
            );
            markdown.push_str(&format!(
                "### {}\n\n`{path}:{line}`\n\n{fence}nieve\n{signature}\n{fence}\n\n",
                entry.declaration.name
            ));
            declarations.push(json!({"name":entry.declaration.name,"signature":signature,"path":path,"line":line}));
        }
        documentation::output(
            format,
            &markdown,
            &json!({"kind":"declarations", "declarations":declarations}),
        )
    }
}
