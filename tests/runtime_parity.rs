//! Runtime parity between the tree evaluator and FuseVM.

use std::path::Path;
use std::process::{Command, Stdio};

fn examples_run() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/run"))
}

const CLOCK_EXAMPLE: &str = "time_random.nv";

#[derive(Debug, PartialEq, Eq)]
struct Capture {
    stdout: String,
    stderr: String,
    status: Option<i32>,
}

fn run_engine(file: &Path, args: &[&str], vm: bool) -> Capture {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nieve"));
    cmd.arg("run");
    if !vm {
        cmd.arg("--tree");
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
fn clock_and_random_output_has_expected_shape() {
    for vm in [false, true] {
        let output = run_engine(&examples_run().join(CLOCK_EXAMPLE), &[], vm);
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
