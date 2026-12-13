//! Freeze the runtime oracle. Capture with NIEVE_BLESS_GOLDEN=1 before removing it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn workspace() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nieve"));
    command
        .current_dir(workspace())
        .env("HOME", "/nieve-golden-home")
        .env_remove("NIEVE_GREETING")
        .env_remove("NIEVE_TEST_TREE")
        .stdin(Stdio::null());
    command
}

fn bless() -> bool {
    std::env::var_os("NIEVE_BLESS_GOLDEN").is_some_and(|value| value == "1")
}

fn canonical_text(bytes: &[u8]) -> String {
    let text = String::from_utf8(bytes.to_vec()).expect("UTF-8 CLI output");
    text.replace(workspace().to_str().unwrap(), "<workspace>")
}

fn compare(path: &Path, actual: &str) {
    if bless() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, actual).unwrap();
    } else {
        assert_eq!(
            fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
            actual,
            "{}",
            path.display()
        );
    }
}

fn run_case(name: &str, path: &Path, args: &[&str], json: bool) {
    let mut run = command();
    run.arg("run");
    if bless() {
        run.arg("--tree");
    }
    if json {
        run.arg("--json-errors");
    }
    run.arg(path);
    if !args.is_empty() {
        run.arg("--").args(args);
    }
    let output = run.output().unwrap();
    let prefix = workspace().join("tests/golden/run").join(name);
    compare(
        &prefix.with_extension("stdout"),
        &canonical_text(&output.stdout),
    );
    compare(
        &prefix.with_extension("stderr"),
        &canonical_text(&output.stderr),
    );
    compare(
        &prefix.with_extension("status"),
        &format!("{}\n", output.status.code().expect("process exited")),
    );
    if !args.is_empty() {
        compare(
            &prefix.with_extension("args"),
            &format!("{}\n", args.join("\n")),
        );
    }
}

#[test]
fn run_goldens() {
    let mut files: Vec<PathBuf> = fs::read_dir(workspace().join("examples/run"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "nv"))
        .collect();
    files.sort();
    for path in files {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let args: &[&str] = match name {
            "time_random" => continue, // Covered by the independent clock smoke test.
            "deploy" => &["api", "-e", "prod", "--tag", "stable", "--include", "src"],
            "echo" => &["hello", "--loud", "--times", "3"],
            "greet" => &["ada", "grace"],
            "nested" => &["-q", "config", "-f", "a.toml", "--long"],
            "shebang_echo" => &["hello"],
            "tasks_cmds" => &["db", "migrate", "2"],
            "tool" => &["sw", "main", "--create"],
            _ => &[],
        };
        run_case(name, &path, args, false);
    }
    for name in [
        "depth_limit",
        "throw_intrinsic",
        "mutable_places",
        "match_patterns",
        "numeric_intrinsics",
        "text_intrinsics",
    ] {
        run_case(
            name,
            &PathBuf::from(format!("tests/support/{name}.nv")),
            &[],
            false,
        );
    }
    run_case(
        "json_error",
        Path::new("examples/run/divide_by_zero.nv"),
        &[],
        true,
    );
}

#[test]
#[ignore = "exhausts the CLI's default 100 million fuel budget"]
fn fuel_limit_golden() {
    run_case(
        "fuel_limit",
        Path::new("tests/support/fuel_limit.nv"),
        &[],
        false,
    );
}

fn stable_test_output(output: Output, json: bool) -> String {
    let text = canonical_text(&output.stdout);
    let text = if json {
        text
    } else {
        let lines: Vec<_> = text
            .lines()
            .filter(|line| !line.starts_with("Duration  "))
            .map(|line| {
                if line.starts_with("✓ ") || line.starts_with("× ") {
                    return line
                        .rsplit_once(" (")
                        .filter(|(_, duration)| {
                            duration
                                .strip_suffix("ms)")
                                .is_some_and(|value| value.parse::<f64>().is_ok())
                        })
                        .map_or(line, |(label, _)| label);
                }
                line
            })
            .collect();
        lines.join("\n") + "\n"
    };
    format!(
        "status {}\n{text}stderr\n{}",
        output.status.code().expect("process exited"),
        canonical_text(&output.stderr)
    )
}

#[test]
fn test_runner_goldens() {
    for (name, path) in [
        ("standalone", "examples/test"),
        ("package", "examples/test/package"),
        ("assertions", "tests/support/reporting_tests.nv"),
    ] {
        for json in [false, true] {
            let mut test = command();
            test.args(["test", path]);
            if bless() {
                test.env("NIEVE_TEST_TREE", "1");
            }
            if json {
                test.args(["--list", "--format", "json"]);
            }
            let suffix = if json { "-list-json" } else { "" };
            let file = workspace().join(format!("tests/golden/test/{name}{suffix}.txt"));
            compare(&file, &stable_test_output(test.output().unwrap(), json));
        }
    }
}
