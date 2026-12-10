use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_analysis::{DiscoveredTest, Package, is_source_directory, is_source_file};
use nieve_session::Session;

/// Discover tests declared with `#[test]`. Running them is not implemented yet; use `--list`.
#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve test --list",
        help = "List every `#[test]` in the current package"
    ),
    example(
        "nieve test examples/test --list --format json",
        help = "List tests as JSON for editors and tools"
    ),
    output("text", default, help = "One test id per line"),
    output(
        "json",
        media_type = "application/json",
        framing = "json",
        help = "One JSON array of discovered tests"
    ),
    exit_code(0, "Listed tests, or no tests found with --pass-with-no-tests"),
    exit_code(1, "No tests found"),
    exit_code(
        2,
        "Invalid invocation, analysis failed, or running is not implemented"
    )
)]
pub(super) struct Test {
    /// Package directory, source directory, or file to search. Defaults to the current directory
    #[usage(default = ".")]
    path: PathBuf,
    /// Print discovered test ids and exit without running
    #[usage(long)]
    list: bool,
    /// Output format for `--list`
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
    /// Exit 0 when no tests are found
    #[usage(long)]
    pass_with_no_tests: bool,
}

impl Test {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        if !self.list {
            return Err(
                "running tests is not implemented yet; pass --list to print discovered tests"
                    .into(),
            );
        }
        let directory = self.path.is_dir();
        let unit = unit_for(&self.path, directory)?;
        let mut session = Session::new();
        let package = match &unit.package {
            Some(root) => session.load_package(root).and_then(|package| {
                session.include_files(package, &unit.selected)?;
                Ok(package)
            }),
            None => session.load_detached(&unit.directory, &unit.selected),
        }
        .map_err(|error| error.to_string())?;
        let snapshot = session.snapshot();
        let analysis = snapshot
            .analysis(package)
            .map_err(|_| "analysis was cancelled".to_owned())?;
        let inputs = snapshot
            .package_inputs(package)
            .map_err(|_| "analysis was cancelled".to_owned())?;
        let root = canonical_dir(unit.package.as_deref().unwrap_or(unit.directory.as_path()))?;
        let tests = analysis.discovered_tests(|file| {
            let Some(source) = inputs.get(file.index()) else {
                return format!("#{}", file.index());
            };
            display_path(&root, snapshot.path(*source).as_path())
        });
        if tests.is_empty() {
            return Ok(if self.pass_with_no_tests {
                ExitCode::SUCCESS
            } else {
                eprintln!("error: no tests found");
                ExitCode::from(1)
            });
        }
        if self.format == "json" {
            print_json(&tests, &root, |file| {
                inputs
                    .get(file)
                    .map(|source| display_path(&root, snapshot.path(*source).as_path()))
                    .unwrap_or_else(|| format!("#{file}"))
            })?;
        } else {
            for test in &tests {
                println!("{}", test.id);
            }
        }
        Ok(ExitCode::SUCCESS)
    }
}

fn print_json(
    tests: &[DiscoveredTest],
    _root: &Path,
    file_path: impl Fn(usize) -> String,
) -> Result<(), String> {
    let listed: Vec<serde_json::Value> = tests
        .iter()
        .map(|test| {
            let mut object = serde_json::Map::new();
            object.insert("id".into(), test.id.clone().into());
            object.insert("function".into(), test.function.clone().into());
            if let Some(name) = &test.display_name {
                object.insert("name".into(), name.clone().into());
            }
            if let Some(group) = &test.group {
                object.insert("group".into(), group.clone().into());
            }
            object.insert("file".into(), file_path(test.file.index()).into());
            object.insert("only".into(), test.only.into());
            if let Some(skip) = &test.skip {
                object.insert("skip".into(), skip.clone().into());
            }
            object.insert("todo".into(), test.todo.into());
            object.insert("fails".into(), test.fails.into());
            object.into()
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&listed).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn display_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn canonical_dir(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|error| path_error(path, error))
}

struct Unit {
    selected: Vec<PathBuf>,
    package: Option<PathBuf>,
    directory: PathBuf,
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
        let _ = is_source_directory(parent).map_err(|error| path_error(parent, error))?;
        source_files_in_directory(parent)?
    } else {
        vec![path.to_owned()]
    };
    let package = if directory || is_source_file(path) {
        Package::for_source_directory(parent).map_err(|error| path_error(parent, error))?
    } else {
        None
    };
    let Some(package) = package else {
        let mut selected = canonical(&selected)?;
        selected.sort();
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
