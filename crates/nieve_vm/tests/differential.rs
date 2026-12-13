//! Differential: every `examples/run/*.nv` on the tree interpreter and the VM.
//!
//! Programs the VM cannot run yet are listed in [`SKIP`] with a reason. Both
//! engines must agree on stdout, stderr and exit status for the rest.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

fn nieve_bin() -> PathBuf {
    // Prefer the workspace binary under target/; fall back to PATH.
    let from_env = std::env::var_os("CARGO_BIN_EXE_nieve").map(PathBuf::from);
    if let Some(path) = from_env {
        return path;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/nieve")
}

fn examples_run() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/run")
}

/// Programs the VM does not run yet (and why). Keep this list in the task report.
const SKIP: &[(&str, &str)] = &[
    (
        "time_random.nv",
        "prints the wall clock, so stdout differs between any two runs on either engine",
    ),
    (
        "term_permissions.nv",
        "host calls that pass or return enum values (RunValue variants) are not converted on the VM yet",
    ),
    (
        "process_run.nv",
        "host calls that pass or return enum values (RunValue variants) are not converted on the VM yet",
    ),
    (
        "fs_roundtrip.nv",
        "enum values returned by host calls (Stat.kind) print as a tag list on the VM; RunValue variants are not converted back yet",
    ),
    (
        "unsupported_lambda.nv",
        "lambdas are not executable on either engine yet; VM lowering records them but does not emit callable sub_entries",
    ),
    (
        "shapes.nv",
        "match + for + inherent methods need more chunk coverage before differential lock-in",
    ),
    (
        "greet.nv",
        "for-over-List plus env host; deferred until list iteration is solid",
    ),
    (
        "integer_overflow.nv",
        "match on Option from checked_add still needs end-to-end variant tags",
    ),
    (
        "tool.nv",
        "CLI subcommand enum match not yet covered end-to-end on the VM",
    ),
    (
        "deploy.nv",
        "CLI enum/Option/Vec binding is tree-side; VM path not exercised",
    ),
    (
        "nested.nv",
        "CLI nesting / subcommands; no runnable main body for the VM",
    ),
    (
        "tasks_cmds.nv",
        "cli::command sugar; empty main only — covered indirectly",
    ),
    (
        "echo.nv",
        "default arguments at the call site are not filled by HIR yet",
    ),
    (
        "shebang_echo.nv",
        "same default/positional binding path as echo; shebang rewrite is tree-side",
    ),
];

struct Capture {
    stdout: String,
    stderr: String,
    status: i32,
}

fn run_engine(file: &Path, args: &[&str], vm: bool) -> Capture {
    let mut cmd = Command::new(nieve_bin());
    cmd.arg("run");
    if vm {
        cmd.arg("--vm");
    }
    cmd.arg(file);
    if !args.is_empty() {
        cmd.arg("--");
        cmd.args(args);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = cmd.output().expect("spawn nieve run");
    Capture {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        status: output.status.code().unwrap_or(1),
    }
}

#[test]
fn examples_run_match_tree_and_vm() {
    let dir = examples_run();
    assert!(dir.is_dir(), "missing {}", dir.display());
    let skip: BTreeMap<&str, &str> = SKIP.iter().copied().collect();
    let mut ran = 0usize;
    let mut skipped = 0usize;

    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("nv"))
        .collect();
    entries.sort();

    // Ensure the CLI binary exists (compiles the root package once).
    let status = Command::new("cargo")
        .args(["build", "-q", "-p", "nieve"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .status()
        .expect("cargo build nieve");
    assert!(status.success(), "failed to build nieve CLI");

    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(reason) = skip.get(name.as_str()) {
            skipped += 1;
            eprintln!("skip {name}: {reason}");
            continue;
        }
        let tree = run_engine(&path, &[], false);
        let vm = run_engine(&path, &[], true);
        assert_eq!(
            tree.status, vm.status,
            "{name}: exit status tree={} vm{}\n--- tree stdout ---\n{}\n--- vm stdout ---\n{}\n--- tree stderr ---\n{}\n--- vm stderr ---\n{}",
            tree.status, vm.status, tree.stdout, vm.stdout, tree.stderr, vm.stderr
        );
        assert_eq!(
            tree.stdout, vm.stdout,
            "{name}: stdout mismatch\n--- tree ---\n{:?}\n--- vm ---\n{:?}",
            tree.stdout, vm.stdout
        );
        // stderr may include diagnostic framing differences only when both are empty
        // for happy paths; compare as-is for now.
        assert_eq!(
            tree.stderr, vm.stderr,
            "{name}: stderr mismatch\n--- tree ---\n{:?}\n--- vm ---\n{:?}",
            tree.stderr, vm.stderr
        );
        ran += 1;
    }
    assert!(ran > 0, "expected at least one differential program");
    let _ = (ran, skipped);
    let mut out = std::io::stderr().lock();
    let _ = writeln!(out, "differential: ran {ran}, skipped {skipped}");
}

#[test]
fn fizzbuzz_fuel_and_speed() {
    let status = Command::new("cargo")
        .args(["build", "-q", "-p", "nieve"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .status()
        .expect("cargo build nieve");
    assert!(status.success());

    let path = examples_run().join("fizzbuzz.nv");
    let start = Instant::now();
    let tree = run_engine(&path, &[], false);
    let tree_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let vm = run_engine(&path, &[], true);
    let vm_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(tree.stdout, vm.stdout);
    assert_eq!(tree.status, vm.status);
    // Fuel: report via env for the handoff report. Default RunLimits.fuel is 1e8;
    // the VM consumes one FuelCheck per function entry / back-edge.
    eprintln!(
        "fizzbuzz: tree={tree_ms:.3}ms vm={vm_ms:.3}ms status={} fuel_limit={}",
        tree.status,
        nieve_analysis::db::RunLimits::default().fuel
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
    assert_ne!(vm.status, 0);
    assert!(
        !vm.stderr.contains("panicked"),
        "vm panicked: {}",
        vm.stderr
    );
}
