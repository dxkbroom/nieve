use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_frontend::{
    Diagnostic, FileId, Package, ParsedSource, analyze_files, analyze_package, is_source_directory,
    is_source_file,
};

use crate::{report, source};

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

impl Check {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let directory = self.file.is_dir();
        let package = if directory {
            Package::at(&self.file).map_err(|error| path_error(&self.file, error))?
        } else {
            None
        };
        let mut reports = if let Some(package) = package {
            let selected = package
                .source_files()
                .map_err(|error| path_error(&self.file, error))?;
            let paths = package
                .analysis_source_files()
                .map_err(|error| path_error(&self.file, error))?;
            let selected: Vec<_> = selected
                .iter()
                .map(|path| path.canonicalize().map_err(|error| path_error(path, error)))
                .collect::<Result<_, _>>()?;
            check_sources(paths, Some(&selected), Some(&package))?
        } else {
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
            if let Some(package) = package {
                let mut paths = package
                    .analysis_source_files()
                    .map_err(|error| path_error(package.root(), error))?;
                let selected: Vec<_> = selected
                    .iter()
                    .map(|path| path.canonicalize().map_err(|error| path_error(path, error)))
                    .collect::<Result<_, _>>()?;
                paths.extend(selected.iter().cloned());
                paths.sort();
                paths.dedup();
                check_sources(paths, Some(&selected), Some(&package))?
            } else {
                check_sources(selected, None, None)?
            }
        };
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
                    report.text,
                    &report.parsed,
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
}

struct CheckedSource {
    path: PathBuf,
    text: String,
    parsed: ParsedSource,
    diagnostics: Vec<Diagnostic>,
}

fn check_sources(
    paths: Vec<PathBuf>,
    selected: Option<&[PathBuf]>,
    package: Option<&Package>,
) -> Result<Vec<CheckedSource>, String> {
    let sources: Vec<_> = paths
        .iter()
        .map(|path| source::parse_file(path))
        .collect::<Result<_, _>>()?;
    let inputs: Vec<_> = sources
        .iter()
        .map(|(text, parsed)| (parsed, text.as_str()))
        .collect();
    let analysis = match package {
        Some(package) => {
            let root = package
                .source_root()
                .canonicalize()
                .map_err(|error| path_error(package.root(), error))?;
            analyze_package(&inputs, paths.clone(), &root)
        }
        None => analyze_files(&inputs),
    };
    let diagnostics: Vec<_> = (0..sources.len())
        .map(|index| analysis.diagnostics(FileId::new(index)).to_vec())
        .collect();
    Ok(paths
        .into_iter()
        .zip(sources)
        .zip(diagnostics)
        .filter(|((path, _), diagnostics)| {
            !diagnostics.is_empty() && selected.is_none_or(|selected| selected.contains(path))
        })
        .map(|((path, (text, parsed)), diagnostics)| CheckedSource {
            path,
            text,
            parsed,
            diagnostics,
        })
        .collect())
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
