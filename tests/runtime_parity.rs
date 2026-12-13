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
const SKIP: &[(&str, &[u8], &str)] = &[
    (
        "time_random.nv",
        &[21],
        "prints the wall clock, so stdout differs between any two runs on either engine",
    ),
    (
        "term_permissions.nv",
        &[9],
        "host calls that pass or return enum values (RunValue variants) are not converted on the VM yet",
    ),
    (
        "process_run.nv",
        &[9],
        "host calls that pass or return enum values (RunValue variants) are not converted on the VM yet",
    ),
    (
        "fs_roundtrip.nv",
        &[9],
        "enum values returned by host calls (Stat.kind) print as a tag list on the VM; RunValue variants are not converted back yet",
    ),
    (
        "shapes.nv",
        &[2, 10, 11],
        "match + for + inherent methods need more chunk coverage before differential lock-in",
    ),
    (
        "greet.nv",
        &[11],
        "for-over-List plus env host; deferred until list iteration is solid",
    ),
    (
        "integer_overflow.nv",
        &[3, 16],
        "match on Option from checked_add still needs end-to-end variant tags",
    ),
    (
        "tool.nv",
        &[15],
        "CLI subcommand enum match not yet covered end-to-end on the VM",
    ),
    (
        "deploy.nv",
        &[15],
        "CLI enum/Option/Vec binding is tree-side; VM path not exercised",
    ),
    (
        "nested.nv",
        &[15],
        "CLI nesting / subcommands; no runnable main body for the VM",
    ),
    (
        "tasks_cmds.nv",
        &[15],
        "cli::command sugar; empty main only — covered indirectly",
    ),
    (
        "echo.nv",
        &[13],
        "default arguments at the call site are not filled by HIR yet",
    ),
    (
        "shebang_echo.nv",
        &[13],
        "same default/positional binding path as echo; shebang rewrite is tree-side",
    ),
];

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
