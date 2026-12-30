use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_analysis::{Diagnostic, Package, ParsedSource, is_source_directory, is_source_file};
use nieve_session::{HostPackageSource, Session};

use crate::report;

#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve check main.nv --format json",
        help = "Inspect diagnostic codes and spans"
    ),
    example(
        "nieve check examples/host/scripts/joined.nv --host examples/host/engine",
        help = "Check a script against the declarations a host application provides"
    ),
    output("text", default, help = "Human-readable diagnostics"),
    output(
        "json",
        media_type = "application/json",
        framing = "json",
        help = "One JSON array of diagnostics"
    ),
    exit_code(0, "No error diagnostics"),
    exit_code(1, "At least one error diagnostic"),
    exit_code(2, "Invalid invocation or analysis could not be completed")
)]
pub(super) struct Check {
    /// Nieve source file, source directory, copo, or workspace to check
    file: PathBuf,
    /// Diagnostic output format
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
    /// Directory of a host copo: its `.nv` files declare what a host application provides,
    /// and scripts import them as `<directory name>::<module>`
    #[usage(long, value_name = "DIR")]
    host: Vec<PathBuf>,
}

/// What `nieve check` analyzes and which of its files it reports.
struct Unit {
    /// The files to report, in output order.
    selected: Vec<PathBuf>,
    /// The owning copo root, or `None` for files outside any copo.
    package: Option<PathBuf>,
    /// The identity of a detached unit.
    directory: PathBuf,
}

impl Check {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let directory = self.file.is_dir();
        let workspace = if directory && self.file.join("workspace.nv").is_file() {
            Some(self.file.as_path())
        } else if self.file.ends_with("workspace.nv") && self.file.is_file() {
            Some(parent_directory(&self.file))
        } else {
            None
        };
        let mut session = Session::with_vfs(Box::new(super::run::shebang::ShebangVfs::std()));
        if !self.host.is_empty() {
            let hosts = self
                .host
                .iter()
                .map(|directory| HostPackageSource::read_directory(directory))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            session
                .set_host_api(hosts)
                .map_err(|error| error.to_string())?;
        }
        let mut selected = Vec::new();
        let mut members = Vec::new();
        let single = if let Some(root) = workspace {
            let workspace = session
                .load_workspace(root)
                .map_err(|error| path_error(root, error))?;
            members = session.workspace_members(workspace);
            None
        } else {
            let unit = self.unit(directory)?;
            let package = match unit.package {
                Some(root) => {
                    let package = session
                        .load_package(&root)
                        .map_err(|error| path_error(&root, error))?;
                    session
                        .include_files(package, &unit.selected)
                        .map_err(|error| path_error(&root, error))?;
                    members.push((package, root));
                    package
                }
                None => session
                    .load_detached(&unit.directory, &unit.selected)
                    .map_err(|error| error.to_string())?,
            };
            for path in unit.selected {
                let file = session
                    .load_file(&path)
                    .map_err(|error| path_error(&path, error))?;
                selected.push((package, file));
            }
            Some(package)
        };
        if self.host.is_empty() {
            for (member, root) in &members {
                session
                    .set_package_host_api(*member, HostPackageSource::read_configured(root)?)
                    .map_err(|error| error.to_string())?;
            }
        }
        let snapshot = session.snapshot();
        let project = if let Some(package) = single {
            snapshot.project_diagnostics(package).map_err(cancelled)?
        } else {
            for (member, _) in members {
                selected.extend(
                    snapshot
                        .package_files(member)
                        .iter()
                        .map(|&file| (member, file)),
                );
            }
            snapshot.graph().map_err(cancelled)?.diagnostics().to_vec()
        };
        let mut reports = Vec::new();
        for diagnostic in project {
            let file = diagnostic.file;
            reports.push(CheckedSource {
                path: snapshot.path(file).as_path().to_owned(),
                text: snapshot.text(file),
                parsed: snapshot.parse(file),
                diagnostics: vec![diagnostic.diagnostic],
            });
        }
        reports.dedup_by(|next, previous| {
            next.path == previous.path && {
                previous.diagnostics.append(&mut next.diagnostics);
                true
            }
        });
        for (package, file) in selected {
            let diagnostics = snapshot
                .diagnostics(package, file)
                .map_err(cancelled)?
                .unwrap_or_default();
            if diagnostics.is_empty() {
                continue;
            }
            reports.push(CheckedSource {
                path: if directory || workspace.is_some() {
                    snapshot.path(file).as_path().to_owned()
                } else {
                    self.file.clone()
                },
                text: snapshot.text(file),
                parsed: snapshot.parse(file),
                diagnostics,
            });
        }
        let clean = reports
            .iter()
            .all(|report| report.diagnostics.iter().all(Diagnostic::is_warning));
        if self.format == "json" {
            report::print_json(
                reports
                    .iter()
                    .map(|report| (report.path.as_path(), report.diagnostics.as_slice())),
            );
        } else {
            for report in reports {
                report::print_text(
                    &report.path,
                    report.text.to_string(),
                    report.parsed,
                    &report.diagnostics,
                );
            }
        }

        Ok(if clean {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        })
    }

    /// Decide what to analyze. A copo directory checks the copo; a source directory or a
    /// file under a copo's `src/` or `test/` is checked in that copo's context; anything
    /// else is a detached file or directory.
    fn unit(&self, directory: bool) -> Result<Unit, String> {
        let package = if directory {
            Package::at(&self.file).map_err(|error| path_error(&self.file, error))?
        } else {
            None
        };
        if let Some(package) = package {
            let mut selected = canonical(
                &package
                    .source_files()
                    .map_err(|error| path_error(&self.file, error))?,
            )?;
            selected.sort();
            return Ok(Unit {
                selected,
                package: Some(package.root().to_owned()),
                directory: self.file.clone(),
            });
        }
        let parent = if directory {
            self.file.as_path()
        } else {
            parent_directory(&self.file)
        };
        let selected = if directory {
            if !is_source_directory(parent).map_err(|error| path_error(parent, error))? {
                return Err(format!(
                    "{}: copo source files must be under src/ or test/",
                    parent.display()
                ));
            }
            source_files_in_directory(parent)?
        } else {
            vec![self.file.clone()]
        };
        let package = if directory || is_source_file(&self.file) {
            Package::for_source_directory(parent).map_err(|error| path_error(parent, error))?
        } else {
            None
        };
        let Some(package) = package else {
            return Ok(Unit {
                selected,
                package: None,
                directory: parent.to_owned(),
            });
        };
        let mut selected = canonical(&selected)?;
        selected.sort();
        Ok(Unit {
            selected,
            package: Some(package.root().to_owned()),
            directory: parent.to_owned(),
        })
    }
}

struct CheckedSource<'a> {
    path: PathBuf,
    text: std::sync::Arc<str>,
    parsed: &'a ParsedSource,
    diagnostics: Vec<Diagnostic>,
}

fn cancelled(_: nieve_session::Cancelled) -> String {
    "analysis was cancelled".to_owned()
}

fn canonical(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    paths
        .iter()
        .map(|path| path.canonicalize().map_err(|error| path_error(path, error)))
        .collect()
}

fn parent_directory(file: &Path) -> &Path {
    file.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn source_files_in_directory(directory: &Path) -> Result<Vec<PathBuf>, String> {
    nieve_analysis::source_files_in_directory(directory)
        .map_err(|error| path_error(directory, error))
}

fn path_error(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}
