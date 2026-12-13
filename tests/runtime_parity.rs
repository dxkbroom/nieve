//! Runtime parity between the tree evaluator and FuseVM.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

fn examples_run() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/run"))
}

fn arguments(name: &str) -> &[&str] {
    match name {
        "deploy.nv" => &["api", "-e", "prod", "--tag", "stable", "--include", "src"],
        "echo.nv" => &["hello", "--loud", "--times", "3"],
        "greet.nv" => &["ada", "grace"],
        "nested.nv" => &["-q", "config", "-f", "a.toml", "--long"],
        "shebang_echo.nv" => &["hello"],
        "tasks_cmds.nv" => &["db", "migrate", "2"],
        "tool.nv" => &["sw", "main", "--create"],
        _ => &[],
    }
}

// Gap numbers refer to handoff task 018.
/// Programs the VM does not run yet (and why). Keep this list in the task report.
const SKIP: &[(&str, &[u8], &str)] = &[(
    "time_random.nv",
    &[21],
    "prints the wall clock, so stdout differs between any two runs on either engine",
)];

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    stdout: String,
    stderr: String,
    status: Option<i32>,
}

fn run_engine(file: &Path, args: &[&str], vm: bool) -> Capture {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nieve"));
    cmd.arg("run");
    if vm {
        cmd.arg("--vm");
    }
    cmd.arg(file).env_remove("NIEVE_GREETING");
    if !args.is_empty() {
        cmd.arg("--");
        cmd.args(args);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = cmd.output().expect("spawn nieve run");
    Capture {
        stdout: String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        stderr: String::from_utf8(output.stderr).expect("UTF-8 stderr"),
        status: output.status.code(),
    }
}

#[test]
fn examples_run_match_tree_and_vm() {
    let dir = examples_run();
    assert!(dir.is_dir(), "missing {}", dir.display());
    let mut pending: BTreeMap<_, _> = SKIP
        .iter()
        .map(|&(name, gaps, reason)| (name, (gaps, reason)))
        .collect();
    assert_eq!(pending.len(), SKIP.len(), "duplicate parity ledger entries");
    let mut ran = 0;
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read run examples")
        .map(|entry| entry.expect("read run example").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "nv"))
        .collect();
    entries.sort();

    for path in entries {
        let name = path.file_name().unwrap().to_str().unwrap();
        let args = arguments(name);
        let tree = run_engine(&path, args, false);
        let expected = match name {
            "divide_by_zero.nv" | "integer_overflow.nv" => 1,
            "unsupported_lambda.nv" => 70,
            "exit_status.nv" => 3,
            "missing_host_op.nv" | "missing_signal.nv" => 69,
            _ => 0,
        };
        assert_eq!(tree.status, Some(expected), "{name}: {tree:?}");
        if let Some((gaps, reason)) = pending.remove(name) {
            eprintln!("skip {name}, gaps {gaps:?}: {reason}");
            continue;
        }
        let vm = run_engine(&path, args, true);
        assert_eq!(tree, vm, "{name}: stdout, stderr or status differs");
        ran += 1;
    }
    assert!(ran > 0, "expected at least one differential program");
    assert!(
        pending.is_empty(),
        "orphaned parity ledger entries: {pending:?}"
    );
    eprintln!("differential: ran {ran}, skipped {}", SKIP.len());
}

#[test]
fn clock_and_random_output_has_expected_shape() {
    for vm in [false, true] {
        let output = run_engine(&examples_run().join("time_random.nv"), &[], vm);
        assert_eq!(output.status, Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let lines: Vec<_> = output.stdout.lines().collect();
        assert_eq!(lines.len(), 5, "{output:?}");
        assert!(
            lines[..4].iter().all(|line| line.parse::<i64>().is_ok()),
            "{output:?}"
        );
        assert!(lines[4].parse::<f64>().is_ok(), "{output:?}");
    }
}

#[test]
fn fizzbuzz_fuel_and_speed() {
    let path = examples_run().join("fizzbuzz.nv");
    let start = Instant::now();
    let tree = run_engine(&path, &[], false);
    let tree_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let vm = run_engine(&path, &[], true);
    let vm_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(tree.stdout, vm.stdout);
    assert_eq!(tree.status, vm.status);
    eprintln!(
        "fizzbuzz: tree={tree_ms:.3}ms vm={vm_ms:.3}ms status={:?}",
        tree.status
    );
}

#[test]
fn numeric_intrinsics_match_tree_and_vm() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/numeric_intrinsics.nv"
    ));
    let tree = run_engine(path, &[], false);
    assert_eq!(tree.status, Some(0), "{tree:?}");
    assert_eq!(tree, run_engine(path, &[], true));
}

#[test]
fn numeric_traps_match_tree_and_vm() {
    use indoc::formatdoc;

    let directory = std::env::temp_dir().join(format!("nieve-numeric-{}", std::process::id()));
    std::fs::create_dir(&directory).expect("create numeric fixture directory");
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let fixture = Fixture(directory);
    let path = fixture.0.join("numeric_trap.nv");

    for (ty, max) in [
        ("Int", "9223372036854775807"),
        ("UInt8", "255"),
        ("UInt64", "18446744073709551615"),
    ] {
        for (operator, left, right, message) in [
            ("add", max, "1", "integer overflow"),
            (
                "subtract",
                if ty == "Int" {
                    "-9223372036854775808"
                } else {
                    "0"
                },
                "1",
                "integer overflow",
            ),
            ("multiply", max, "2", "integer overflow"),
            ("divide", max, "0", "division by zero"),
        ] {
            std::fs::write(
                &path,
                formatdoc! {r#"
                    #![scope::import(sys::io, members: [println])]
                    #![scope::import(nv::op, members: [multiply])]

                    function main() -> Unit {{
                        println({operator}(#:{ty}({left}), #:{ty}({right})));
                    }}
                "#},
            )
            .expect("write numeric trap");
            let tree = run_engine(&path, &[], false);
            assert_eq!(tree.status, Some(1), "{ty} {operator}: {tree:?}");
            assert!(tree.stderr.contains(message), "{ty} {operator}: {tree:?}");
            assert_eq!(tree, run_engine(&path, &[], true), "{ty} {operator}");
        }
    }
}

/// i64::MIN divided by -1 overflows. Both engines must report it as an arithmetic failure instead
/// of the VM panicking in Rust integer division.
#[test]
fn min_int_divided_by_minus_one_fails_on_both_engines() {
    let dir = std::env::temp_dir().join(format!("nieve-vm-divmin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("divmin.nv");
    std::fs::write(
        &file,
        "#![scope::import(sys::io, members: [println])]\n\
         function ratio(_ a: Int, _ b: Int) -> Int {\n    divide(a, b)\n}\n\
         function main() -> Unit {\n    let min = subtract(subtract(0, 9223372036854775807), 1);\n    \
         println(ratio(7, 2));\n    println(ratio(min, subtract(0, 1)));\n}\n",
    )
    .expect("write program");
    let tree = run_engine(&file, &[], false);
    let vm = run_engine(&file, &[], true);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(tree.stdout, "3\n", "tree stdout; stderr: {}", tree.stderr);
    assert_eq!(vm.stdout, tree.stdout, "vm stdout; stderr: {}", vm.stderr);
    assert_eq!(vm.status, tree.status, "vm stderr: {}", vm.stderr);
    assert_ne!(vm.status, Some(0));
    assert!(
        !vm.stderr.contains("panicked"),
        "vm panicked: {}",
        vm.stderr
    );
}

#[test]
fn text_intrinsics_match_tree_and_vm() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/text_intrinsics.nv"
    ));
    let tree = run_engine(path, &[], false);
    assert_eq!(tree.status, Some(0), "{tree:?}");
    assert_eq!(tree, run_engine(path, &[], true));
}

#[test]
fn uncaught_error_matches_tree_and_vm() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/throw_intrinsic.nv"
    ));
    let tree = run_engine(path, &[], false);
    assert_eq!(tree.status, Some(1), "{tree:?}");
    assert_eq!(tree.stdout, "before\n");
    assert!(tree.stderr.contains("uncaught error: Broken"), "{tree:?}");
    assert_eq!(tree, run_engine(path, &[], true));
}

#[test]
fn vm_unwinds_to_the_nearest_handler() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/catch_intrinsic.nv"
    ));
    let vm = run_engine(path, &[], true);
    assert_eq!(
        vm,
        Capture {
            status: Some(0),
            stdout: "bad\n7\n".into(),
            stderr: String::new(),
        }
    );
}

#[test]
fn test_runner_reports_match_tree_and_vm() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (target, status) in [
        ("examples/test", 0),
        ("examples/test/package", 0),
        ("tests/support/reporting_tests.nv", 1),
    ] {
        let tree = run_test_engine(root, target, false, false);
        assert_eq!(tree.status, Some(status), "{target}: {tree:?}");
        assert_eq!(tree, run_test_engine(root, target, true, false), "{target}");
        let tree_list = run_test_engine(root, target, false, true);
        assert_eq!(tree_list.status, Some(0), "{target}: {tree_list:?}");
        assert_eq!(
            tree_list,
            run_test_engine(root, target, true, true),
            "{target}: JSON listing"
        );
    }
}

fn run_test_engine(root: &Path, target: &str, vm: bool, list: bool) -> Capture {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nieve"));
    command.current_dir(root).args(["test", target]);
    command.env("NIEVE_TEST_VM", if vm { "1" } else { "0" });
    if list {
        command.args(["--list", "--format", "json"]);
    }
    let output = command.output().expect("spawn nieve test");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    let mut normalized = String::new();
    for line in stdout.lines() {
        if line.starts_with("Duration  ") {
            continue;
        }
        let line = if line.starts_with("✓ ") || line.starts_with("× ") {
            line.rsplit_once(" (")
                .filter(|(_, time)| {
                    time.strip_suffix("ms)")
                        .is_some_and(|millis| millis.parse::<f64>().is_ok())
                })
                .map_or(line, |(name, _)| name)
        } else {
            line
        };
        normalized.push_str(line);
        normalized.push('\n');
    }
    Capture {
        stdout: normalized,
        stderr: String::from_utf8(output.stderr).expect("UTF-8 stderr"),
        status: output.status.code(),
    }
}

#[test]
fn mutations_and_map_values_match_tree_and_vm() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/mutable_places.nv"
    ));
    let tree = run_engine(path, &[], false);
    assert_eq!(tree.status, Some(0), "{tree:?}");
    assert_eq!(tree, run_engine(path, &[], true));
}

#[test]
fn interpolation_uses_defaults_and_builder_writebacks() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/interpolation_defaults.nv"
    ));
    let vm = run_engine(path, &[], true);
    assert_eq!(
        vm,
        Capture {
            status: Some(0),
            stdout: "a hello 14 10 z\n".into(),
            stderr: String::new(),
        }
    );
}

#[test]
fn nested_match_patterns_and_guards_match_both_engines() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/match_patterns.nv"
    ));
    let tree = run_engine(path, &[], false);
    assert_eq!(tree.status, Some(0), "{tree:?}");
    assert_eq!(tree, run_engine(path, &[], true));
}

#[test]
fn vm_runs_if_let_with_typed_variants() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/if_let_patterns.nv"
    ));
    assert_eq!(
        run_engine(path, &[], true),
        Capture {
            status: Some(0),
            stdout: "4\n0\n1\n20\n30\n9\nmatch\n".into(),
            stderr: String::new(),
        }
    );
}

#[test]
fn vm_runs_option_and_result_methods() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/outcome_methods.nv"
    ));
    assert_eq!(
        run_engine(path, &[], true),
        Capture {
            status: Some(0),
            stdout: "true\ntrue\n2\n9\ntrue\ntrue\n4\nbad\n".into(),
            stderr: String::new(),
        }
    );
}
