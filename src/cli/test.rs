use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

use nieve_analysis::{DiscoveredTest, Package, is_source_directory, is_source_file};
use nieve_base::position::line_column;
use nieve_session::{
    CallableKey, Host, PackageData, RunError, RunLimits, RunValue, Session, Snapshot, SourceFile,
};

/// Discover and run tests declared with `#[test]`.
#[derive(usage_rs::Args)]
#[usage(
    example("nieve test", help = "Run every `#[test]` in the current package"),
    example(
        "nieve test --list",
        help = "List every `#[test]` in the current package"
    ),
    example(
        "nieve test examples/test --list --format json",
        help = "List tests as JSON for editors and tools"
    ),
    example(
        "nieve test -t parses_a_port",
        help = "Run tests whose id contains a substring"
    ),
    example(
        "nieve test examples/test/parser_test.nv:17",
        help = "Run the test that contains a file:line"
    ),
    output(
        "text",
        default,
        help = "One test id per line for --list, or the default reporter"
    ),
    output(
        "json",
        media_type = "application/json",
        framing = "json",
        help = "One JSON array of discovered tests (with --list)"
    ),
    exit_code(0, "All selected tests passed, or listed with --list"),
    exit_code(1, "One or more tests failed, or no tests found"),
    exit_code(2, "Invalid invocation or analysis failed"),
    exit_code(70, "The test runner itself failed")
)]
pub(super) struct Test {
    /// Package directory, source directory, or file to search. Defaults to the current directory
    #[usage(default = ".")]
    path: PathBuf,
    /// File path substrings or `file:line` selections
    #[usage(value_name = "FILTER")]
    filters: Vec<String>,
    /// Only tests whose id contains this substring (or equals it with `--exact`)
    #[usage(long = "test-name-pattern", short = 't', value_name = "SUBSTRING")]
    test_name_pattern: Option<String>,
    /// Match `--test-name-pattern` against whole ids
    #[usage(long)]
    exact: bool,
    /// Print discovered test ids and exit without running
    #[usage(long)]
    list: bool,
    /// Output format for `--list`
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
    /// Exit 0 when no tests are found
    #[usage(long)]
    pass_with_no_tests: bool,
    /// Run only tests marked `only: true`
    #[usage(long)]
    only: bool,
}

impl Test {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        if self.exact && self.test_name_pattern.is_none() {
            return Err("--exact requires -t / --test-name-pattern".into());
        }
        if self.format != "text" && self.format != "json" {
            return Err(format!("unknown --format `{}`", self.format));
        }
        if self.format == "json" && !self.list {
            return Err("--format json is only valid with --list".into());
        }

        let mut filters = self.filters;
        let path_text = self.path.to_string_lossy().into_owned();
        let path = match parse_file_line(&path_text) {
            Some((file, Some(line))) => {
                filters.insert(0, format!("{file}:{line}"));
                PathBuf::from(file)
            }
            Some((_, None)) => {
                return Err(format!("invalid file:line path `{path_text}`"));
            }
            None => self.path,
        };
        let directory = path.is_dir();
        let unit = unit_for(&path, directory)?;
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
        let selected = select_tests(
            &tests,
            &filters,
            self.test_name_pattern.as_deref(),
            self.exact,
            self.only,
            |file| {
                inputs
                    .get(file)
                    .map(|source| snapshot.source_text(*source))
                    .unwrap_or("")
            },
            |file| {
                inputs
                    .get(file)
                    .map(|source| display_path(&root, snapshot.path(*source).as_path()))
                    .unwrap_or_else(|| format!("#{file}"))
            },
        )?;

        if selected.is_empty() {
            return Ok(if self.pass_with_no_tests {
                ExitCode::SUCCESS
            } else {
                eprintln!("error: no tests found");
                ExitCode::from(1)
            });
        }

        if self.list {
            if self.format == "json" {
                print_json(&selected, |file| {
                    inputs
                        .get(file)
                        .map(|source| display_path(&root, snapshot.path(*source).as_path()))
                        .unwrap_or_else(|| format!("#{file}"))
                })?;
            } else {
                for test in &selected {
                    println!("{}", test.id);
                }
            }
            return Ok(ExitCode::SUCCESS);
        }

        // Calls nest as Rust recursion in the tree evaluator, so give the run a deep stack.
        let inputs = inputs.to_vec();
        std::thread::Builder::new()
            .name("nieve-test".into())
            .stack_size(512 * 1024 * 1024)
            .spawn(move || run_selected(&snapshot, package, &inputs, &selected, &root))
            .map_err(|error| error.to_string())?
            .join()
            .map_err(|_| "a test thread panicked".to_owned())?
    }
}

fn run_selected(
    snapshot: &Snapshot,
    package: PackageData,
    inputs: &[SourceFile],
    tests: &[DiscoveredTest],
    root: &Path,
) -> Result<ExitCode, String> {
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut todo = 0usize;
    let started = Instant::now();
    // Differential coverage uses both engines until the tree oracle is frozen.
    let run = if std::env::var_os("NIEVE_TEST_TREE").is_some_and(|value| value == "1") {
        Snapshot::run_tree
    } else {
        Snapshot::run
    };
    let mut host = TestHost;
    let mut checked_files = std::collections::HashMap::<usize, Option<String>>::new();

    for test in tests {
        let display = test
            .display_name
            .clone()
            .unwrap_or_else(|| test.function.clone());
        let path = inputs
            .get(test.file.index())
            .map(|source| display_path(root, snapshot.path(*source).as_path()))
            .unwrap_or_else(|| format!("#{}", test.file.index()));

        if test.todo {
            println!("○ {display} (todo)");
            todo += 1;
            continue;
        }
        if let Some(reason) = &test.skip {
            println!("↓ {display} (skipped: {reason})");
            skipped += 1;
            continue;
        }

        let Some(file) = inputs.get(test.file.index()).copied() else {
            println!("× {display}");
            println!("  runner could not resolve the test file");
            failed += 1;
            continue;
        };

        let diagnostic_error = checked_files.entry(test.file.index()).or_insert_with(|| {
            match snapshot.diagnostics(package, file) {
                Ok(Some(diagnostics))
                    if diagnostics
                        .iter()
                        .any(|diagnostic| !diagnostic.is_warning()) =>
                {
                    Some("file has error diagnostics".into())
                }
                Ok(_) => None,
                Err(_) => Some("analysis was cancelled".into()),
            }
        });
        if let Some(message) = diagnostic_error {
            println!("× {display}");
            println!("  {message}");
            failed += 1;
            continue;
        }

        let timer = Instant::now();
        let outcome = run(
            snapshot,
            package,
            file,
            &test.function,
            Vec::new(),
            &mut host,
            RunLimits::default(),
        );
        let millis = timer.elapsed().as_secs_f64() * 1000.0;

        let result = match outcome {
            Ok(result) => result,
            Err(_) => {
                eprintln!("error: analysis was cancelled");
                return Ok(ExitCode::from(2));
            }
        };

        let failure = match result {
            Ok(_) => None,
            Err(RunError::InvalidEntry(message)) => Some(message),
            Err(RunError::MissingEntry(_)) => Some("test function is not a runnable entry".into()),
            Err(error) => Some(format_failure(snapshot, file, &path, &error)),
        };

        let unexpected = match (&failure, test.fails) {
            (None, false) => None,
            (Some(message), false) => Some(message.clone()),
            (None, true) => Some("expected this test to fail".into()),
            (Some(_), true) => None,
        };

        if let Some(message) = unexpected {
            println!("× {display} ({millis:.2}ms)");
            for line in message.lines() {
                println!("  {line}");
            }
            failed += 1;
        } else {
            println!("✓ {display} ({millis:.2}ms)");
            passed += 1;
        }
    }

    let total = passed + failed + skipped + todo;
    println!();
    print!("Tests  ");
    let mut parts = Vec::new();
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if passed > 0 {
        parts.push(format!("{passed} passed"));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    if todo > 0 {
        parts.push(format!("{todo} todo"));
    }
    if parts.is_empty() {
        parts.push("0".into());
    }
    println!("{} ({total})", parts.join(" | "));
    println!(
        "Duration  {:.2}ms",
        started.elapsed().as_secs_f64() * 1000.0
    );

    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn format_failure(snapshot: &Snapshot, file: SourceFile, path: &str, error: &RunError) -> String {
    match error {
        RunError::Assertion(report) => {
            let text = snapshot.source_text(file);
            let location = line_column(text, report.span.start);
            let mut lines = Vec::new();
            match (&report.message, &report.condition) {
                (Some(message), Some(condition)) => {
                    lines.push(format!("Assertion failed: {message}"));
                    lines.push(format!("  {condition}"));
                }
                (Some(message), None) => lines.push(format!("Assertion failed: {message}")),
                (None, Some(condition)) => {
                    lines.push(format!("Assertion failed: {condition}"));
                }
                (None, None) => lines.push("Assertion failed".into()),
            }
            if let (Some((left_source, left_debug)), Some((right_source, right_debug))) =
                (&report.left, &report.right)
            {
                lines.push(format!("  actual    `{left_source}` = {left_debug}"));
                lines.push(format!("  expected  `{right_source}` = {right_debug}"));
            }
            if let Some(detail) = &report.detail
                && !detail.is_empty()
            {
                lines.push(String::new());
                lines.extend(detail.lines().map(str::to_owned));
            }
            lines.push(format!(
                "❯ {path}:{}:{}",
                location.line + 1,
                location.column + 1
            ));
            lines.join("\n")
        }
        RunError::Limit(what) => format!("the test exceeded its {what} limit"),
        other => other.to_string(),
    }
}

fn select_tests<'a>(
    tests: &'a [DiscoveredTest],
    filters: &[String],
    pattern: Option<&str>,
    exact: bool,
    only: bool,
    file_text: impl Fn(usize) -> &'a str,
    file_path: impl Fn(usize) -> String,
) -> Result<Vec<DiscoveredTest>, String> {
    let mut selected = tests.to_vec();

    if !filters.is_empty() {
        let mut matched = Vec::new();
        for filter in filters {
            if let Some((path, line)) = parse_file_line(filter) {
                let line = line.ok_or_else(|| format!("invalid file:line filter `{filter}`"))?;
                let mut best: Option<&DiscoveredTest> = None;
                for test in tests {
                    let file = file_path(test.file.index());
                    if !path_matches(&file, path) {
                        continue;
                    }
                    let text = file_text(test.file.index());
                    let target_line = line.saturating_sub(1);
                    // Attribute spans point at the `test` name, which may sit past column 0.
                    let start_line = line_column(text, test.span.start).line;
                    if start_line <= target_line
                        && best.is_none_or(|current| {
                            line_column(text, current.span.start).line <= start_line
                        })
                    {
                        best = Some(test);
                    }
                }
                match best {
                    Some(test) => matched.push(test.clone()),
                    None => return Err(format!("no test contains {path}:{line}")),
                }
            } else {
                let mut found = false;
                for test in tests {
                    let file = file_path(test.file.index());
                    if path_matches(&file, filter) || test.id.contains(filter) {
                        matched.push(test.clone());
                        found = true;
                    }
                }
                if !found {
                    return Err(format!("no tests matched filter `{filter}`"));
                }
            }
        }
        matched.sort_by(|left, right| left.id.cmp(&right.id));
        matched.dedup_by(|left, right| left.id == right.id);
        selected = matched;
    }

    if let Some(pattern) = pattern {
        selected.retain(|test| {
            if exact {
                test.id == pattern
            } else {
                test.id.contains(pattern)
                    || test.function.contains(pattern)
                    || test
                        .display_name
                        .as_deref()
                        .is_some_and(|name| name.contains(pattern))
            }
        });
    }

    if only {
        selected.retain(|test| test.only);
    }

    Ok(selected)
}

fn parse_file_line(filter: &str) -> Option<(&str, Option<u32>)> {
    let (path, line) = filter.rsplit_once(':')?;
    if path.is_empty() || line.is_empty() || line.contains('/') || line.contains('\\') {
        return None;
    }
    if !line.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((path, line.parse().ok()))
}

fn path_matches(file: &str, filter: &str) -> bool {
    let file = file.replace('\\', "/");
    let filter = filter.replace('\\', "/");
    file.contains(&filter)
        || filter.contains(&file)
        || file.ends_with(filter.as_str())
        || filter.ends_with(file.as_str())
}

fn print_json(tests: &[DiscoveredTest], file_path: impl Fn(usize) -> String) -> Result<(), String> {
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

/// Tests do not grant host packages; any host call fails the test.
struct TestHost;

impl Host for TestHost {
    fn call(
        &mut self,
        function: &CallableKey,
        _arguments: Vec<RunValue>,
    ) -> Result<RunValue, String> {
        Err(format!(
            "host function `{}::{}` is not available while running tests",
            function.module, function.name
        ))
    }
}
