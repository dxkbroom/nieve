use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_frontend::{
    Diagnostic, Package, ParsedSource, analyze_module, is_module_directory, is_module_source,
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
    /// Nieve source file, module directory, or package directory to check
    file: PathBuf,
    /// Diagnostic output format
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
}

impl Check {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let directory = self.file.is_dir();
        let modules = if directory {
            match Package::at(&self.file).map_err(|error| path_error(&self.file, error))? {
                Some(package) => package
                    .module_directories()
                    .map_err(|error| path_error(&self.file, error))?
                    .iter()
                    .map(|directory| module_files(directory))
                    .collect::<Result<_, _>>()?,
                None => {
                    if !is_module_directory(&self.file)
                        .map_err(|error| path_error(&self.file, error))?
                    {
                        return Err(format!(
                            "{}: package modules must be under src/ or test/",
                            self.file.display()
                        ));
                    }
                    vec![module_files(&self.file)?]
                }
            }
        } else {
            vec![file_module(&self.file)?]
        };
        let mut reports = Vec::new();
        for paths in modules {
            reports.extend(check_module(
                paths,
                (!directory).then_some(self.file.as_path()),
            )?);
        }
        let clean = reports.is_empty();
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

fn check_module(
    paths: Vec<PathBuf>,
    selected: Option<&Path>,
) -> Result<Vec<CheckedSource>, String> {
    let sources: Vec<_> = paths
        .iter()
        .map(|path| source::parse_file(path))
        .collect::<Result<_, _>>()?;
    let inputs: Vec<_> = sources
        .iter()
        .map(|(text, parsed)| (parsed, text.as_str()))
        .collect();
    let analysis = analyze_module(&inputs);
    let diagnostics: Vec<_> = (0..sources.len())
        .map(|index| analysis.diagnostics(index).to_vec())
        .collect();
    Ok(paths
        .into_iter()
        .zip(sources)
        .zip(diagnostics)
        .filter(|((path, _), diagnostics)| {
            !diagnostics.is_empty() && selected.is_none_or(|selected| path == selected)
        })
        .map(|((path, (text, parsed)), diagnostics)| CheckedSource {
            path,
            text,
            parsed,
            diagnostics,
        })
        .collect())
}

fn file_module(file: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = if is_module_source(file) {
        let directory = file
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        module_files(directory)?
    } else {
        Vec::new()
    };
    paths.retain(|path| path.file_name() != file.file_name());
    paths.push(file.to_owned());
    paths.sort_by(|left, right| left.file_name().cmp(&right.file_name()));
    Ok(paths)
}

fn module_files(directory: &Path) -> Result<Vec<PathBuf>, String> {
    nieve_frontend::module_files(directory).map_err(|error| path_error(directory, error))
}

fn path_error(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}
