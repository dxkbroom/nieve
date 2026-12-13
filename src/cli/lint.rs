use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_analysis::{Diagnostic, Package, ParsedSource, is_source_directory, is_source_file};
use nieve_config::{ConfigError, LoadedConfig, load_from};
use nieve_lint::{LintOptions, RunFile, Tier, bundled_registry, run_file, validate_lint_config};
use nieve_session::{HostPackageSource, Session};

use crate::report;

#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve lint main.nv --format json",
        help = "Run the checker and bundled lint rules"
    ),
    example(
        "nieve lint --only unused_import --tier file",
        help = "Run one file-tier rule on the current package"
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
    exit_code(
        2,
        "Invalid invocation, config error, or analysis could not be completed"
    )
)]
pub(super) struct Lint {
    /// Nieve source files, directories, or package roots. Defaults to the current directory
    #[usage(default = ".")]
    paths: Vec<PathBuf>,
    /// Diagnostic output format
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
    /// Only run these rule codes (`unused_import` or `nv::unused_import`)
    #[usage(long, value_name = "CODE")]
    only: Vec<String>,
    /// Skip these rule codes
    #[usage(long, value_name = "CODE")]
    skip: Vec<String>,
    /// Restrict rules to one tier (`syntax`, `file`, or `project`)
    #[usage(long, value_name = "TIER")]
    tier: Option<String>,
    /// Directory of a host package
    #[usage(long, value_name = "DIR")]
    host: Vec<PathBuf>,
}

struct Unit {
    selected: Vec<PathBuf>,
    package: Option<PathBuf>,
    directory: PathBuf,
}

impl Lint {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let tier = self
            .tier
            .as_deref()
            .map(|name| {
                Tier::parse(name).ok_or_else(|| {
                    format!("unknown tier `{name}`; expected syntax, file, or project")
                })
            })
            .transpose()?;
        let options = LintOptions {
            only: self.only.clone(),
            skip: self.skip.clone(),
            tier,
        };
        let paths = if self.paths.is_empty() {
            vec![PathBuf::from(".")]
        } else {
            self.paths.clone()
        };
        let start = paths[0].clone();
        let loaded = load_config(&start)?;
        let registry = bundled_registry();
        if let Some(config_path) = loaded.path.as_ref()
            && let Ok(text) = std::fs::read_to_string(config_path)
        {
            validate_lint_config(config_path, &text, &loaded.config, &registry).map_err(
                |errors| {
                    errors
                        .into_iter()
                        .map(|error| error.to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                },
            )?;
        }

        let mut reports = Vec::new();
        for path in &paths {
            let directory = path.is_dir();
            let unit = unit_for(path, directory)?;
            let mut session = Session::new();
            let hosts = self
                .host
                .iter()
                .map(|directory| HostPackageSource::read_directory(directory))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            session
                .set_host_api(hosts)
                .map_err(|error| error.to_string())?;
            let package = match &unit.package {
                Some(root) => session.load_package(root).and_then(|package| {
                    session.include_files(package, &unit.selected)?;
                    Ok(package)
                }),
                None => session.load_detached(&unit.directory, &unit.selected),
            }
            .map_err(|error| error.to_string())?;
            let selected = unit
                .selected
                .iter()
                .map(|path| session.load_file(path).map(|file| (path.clone(), file)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?;
            let snapshot = session.snapshot();
            let analysis = snapshot
                .analysis(package)
                .map_err(|_| "analysis was cancelled".to_owned())?;

            for diagnostic in snapshot.project_diagnostics(package).map_err(cancelled)? {
                let file = diagnostic.file;
                reports.push(LintedSource {
                    path: snapshot.path(file).as_path().to_owned(),
                    text: snapshot.text(file),
                    parsed: snapshot.parse(file).clone(),
                    diagnostics: vec![diagnostic.diagnostic],
                });
            }

            for (path, file) in &selected {
                let checker = snapshot
                    .diagnostics(package, *file)
                    .map_err(cancelled)?
                    .unwrap_or_default();
                let report = run_file(RunFile {
                    registry: &registry,
                    config: &loaded.config,
                    options: &options,
                    analysis,
                    snapshot: &snapshot,
                    package,
                    source: *file,
                    path,
                    checker_diagnostics: checker,
                })?;
                if report.diagnostics.is_empty() {
                    continue;
                }
                reports.push(LintedSource {
                    path: report.path,
                    text: report.text,
                    parsed: report.parsed,
                    diagnostics: report.diagnostics,
                });
            }
        }

        reports.dedup_by(|next, previous| {
            next.path == previous.path && {
                previous.diagnostics.append(&mut next.diagnostics);
                true
            }
        });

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
            for report in &reports {
                report::print_text(
                    &report.path,
                    report.text.to_string(),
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

struct LintedSource {
    path: PathBuf,
    text: std::sync::Arc<str>,
    parsed: ParsedSource,
    diagnostics: Vec<Diagnostic>,
}

fn load_config(start: &Path) -> Result<LoadedConfig, String> {
    match load_from(start) {
        Ok(loaded) => Ok(loaded),
        Err(errors) => Err(format_config_errors(&errors)),
    }
}

fn format_config_errors(errors: &[ConfigError]) -> String {
    errors
        .iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn cancelled(_: nieve_session::Cancelled) -> String {
    "analysis was cancelled".to_owned()
}

fn unit_for(path: &Path, directory: bool) -> Result<Unit, String> {
    let package = if directory {
        Package::at(path).map_err(|error| path_error(path, error))?
    } else {
        None
    };
    if let Some(package) = package {
        let mut selected = canonical(
            &package
                .source_files()
                .map_err(|error| path_error(path, error))?,
        )?;
        selected.sort();
        return Ok(Unit {
            selected,
            package: Some(package.root().to_owned()),
            directory: path.to_owned(),
        });
    }
    let parent = if directory {
        path
    } else {
        parent_directory(path)
    };
    let selected = if directory {
        if !is_source_directory(parent).map_err(|error| path_error(parent, error))? {
            // Treat a plain directory as "check whatever `.nv` files are here" when it is not a
            // package: fall through to detached sources if any, otherwise require src/test.
            let files = source_files_in_directory(parent).unwrap_or_default();
            if files.is_empty() {
                return Err(format!(
                    "{}: package source files must be under src/ or test/",
                    parent.display()
                ));
            }
            files
        } else {
            source_files_in_directory(parent)?
        }
    } else {
        vec![path.to_owned()]
    };
    let package = if directory || is_source_file(path) {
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
