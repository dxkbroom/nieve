use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_frontend::{Diagnostic, Package, ParsedSource, is_source_directory, is_source_file};
use nieve_session::{PackageData, Session, Snapshot};

use crate::report;

#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve check main.nv --format json",
        help = "Inspect diagnostic codes and spans"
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
    /// Nieve source file, source directory, or package directory to check
    file: PathBuf,
    /// Diagnostic output format
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
}

/// What `nieve check` analyzes and which of its files it reports.
struct Unit {
    /// Every file the analysis reads, in analysis order.
    paths: Vec<PathBuf>,
    /// The files to report; `None` reports all of `paths`.
    selected: Option<Vec<PathBuf>>,
    /// The owning package root, or `None` for standalone files.
    package: Option<PathBuf>,
    /// The identity of a standalone unit.
    directory: PathBuf,
}

impl Check {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let directory = self.file.is_dir();
        let unit = self.unit(directory)?;
        let mut session = Session::new();
        let package = match &unit.package {
            Some(root) => session.load_package_files(root, &unit.paths),
            None => session.load_standalone(&unit.directory, &unit.paths),
        }
        .map_err(|error| path_error(&self.file, error))?;
        let snapshot = session.snapshot();
        let mut reports = check_sources(&snapshot, package, &unit)?;
        if !directory {
            for report in &mut reports {
                report.path = self.file.clone();
            }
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

    /// Decide what to analyze. A package directory checks the package; a source directory or a
    /// file under a package's `src/` or `test/` is checked in that package's context; anything
    /// else is a standalone file or directory.
    fn unit(&self, directory: bool) -> Result<Unit, String> {
        let package = if directory {
            Package::at(&self.file).map_err(|error| path_error(&self.file, error))?
        } else {
            None
        };
        if let Some(package) = package {
            let selected = canonical(
                &package
                    .source_files()
                    .map_err(|error| path_error(&self.file, error))?,
            )?;
            let paths = package
                .analysis_source_files()
                .map_err(|error| path_error(&self.file, error))?;
            return Ok(Unit {
                paths,
                selected: Some(selected),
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
                    "{}: package source files must be under src/ or test/",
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
                paths: selected,
                selected: None,
                package: None,
                directory: parent.to_owned(),
            });
        };
        let mut paths = package
            .analysis_source_files()
            .map_err(|error| path_error(package.root(), error))?;
        let selected = canonical(&selected)?;
        paths.extend(selected.iter().cloned());
        paths.sort();
        paths.dedup();
        Ok(Unit {
            paths,
            selected: Some(selected),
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

fn check_sources<'a>(
    snapshot: &'a Snapshot,
    package: PackageData,
    unit: &Unit,
) -> Result<Vec<CheckedSource<'a>>, String> {
    let analysis = snapshot.analysis(package).map_err(cancelled)?;
    let mut reports = Vec::new();
    for (index, (path, &file)) in unit
        .paths
        .iter()
        .zip(snapshot.package_files(package))
        .enumerate()
    {
        let diagnostics = analysis.diagnostics(nieve_frontend::FileId::new(index));
        if diagnostics.is_empty()
            || unit
                .selected
                .as_ref()
                .is_some_and(|selected| !selected.contains(path))
        {
            continue;
        }
        reports.push(CheckedSource {
            path: path.clone(),
            text: snapshot.text(file),
            parsed: snapshot.parse(file),
            diagnostics: diagnostics.to_vec(),
        });
    }
    Ok(reports)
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
    nieve_frontend::source_files_in_directory(directory)
        .map_err(|error| path_error(directory, error))
}

fn path_error(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}
