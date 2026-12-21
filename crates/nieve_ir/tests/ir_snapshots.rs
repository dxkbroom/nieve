//! Nieve IR dumps for a few `examples/ir` programs.

use std::path::{Path, PathBuf};

use expect_test::{Expect, expect};
use nieve_ir::{dump_ir, lower_function};
use nieve_session::Session;

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/ir")
        .join(name)
}

fn dump_example(name: &str) -> String {
    let path = example(name);
    let path_text = path.to_string_lossy();
    let mut session = Session::new();
    let package = session
        .load_detached(path.parent().unwrap(), std::slice::from_ref(&path))
        .expect("load example");
    let snapshot = session.snapshot();
    let mut dumps = Vec::new();
    for function in snapshot.package_functions(package).expect("functions") {
        let Some(signature) = snapshot.function_signature(function).expect("signature") else {
            continue;
        };
        if !signature.module.contains(path_text.as_ref())
            && !signature.module.ends_with(name)
            && !Path::new(&signature.module).ends_with(name)
        {
            continue;
        }
        let Some(hir) = snapshot.function_hir(function).expect("hir") else {
            continue;
        };
        for function in lower_function(&hir) {
            dumps.push(dump_ir(&function).replace(&format!("{}::", signature.module), ""));
        }
    }
    dumps.sort();
    dumps.join("---\n")
}

#[test]
fn hello_ir() {
    check(
        "hello.nv",
        expect![[r#"
            fn main#Function:0 () fn() -> Int
            bb0:
              fuel_check
              %lit0 = Int("42")
              return %lit0
        "#]],
    );
}

#[test]
fn double_ir() {
    check(
        "double.nv",
        expect![[r#"
            fn double#Function:0 (n) fn(_ n: Int) -> Int
            bb0:
              fuel_check
              %bin0 = Add(Int: n, n)
              return %bin0
            ---
            fn main#Function:0 () fn() -> Int
            bb0:
              fuel_check
              %lit0 = Int("21")
              %call1 = call fn double#Function:0(%lit0)
              return %call1
        "#]],
    );
}

#[test]
fn branch_ir() {
    check(
        "branch.nv",
        expect![[r#"
            fn main#Function:0 () fn() -> Int
            bb0:
              fuel_check
              %lit0 = Bool(true)
              %call1 = call fn pick#Function:0(%lit0)
              %lit2 = Bool(false)
              %call3 = call fn pick#Function:0(%lit2)
              %bin4 = Add(Int: %call1, %call3)
              return %bin4
            ---
            fn pick#Function:0 (flag) fn(_ flag: Bool) -> Int
            bb0:
              fuel_check
              branch flag -> bb1, bb2
            bb1:
              %lit0 = Int("1")
              jump bb3(%lit0)
            bb2:
              %lit1 = Int("0")
              jump bb3(%lit1)
            bb3(%phi: any):
              return %phi
        "#]],
    );
}

fn check(name: &str, expected: Expect) {
    expected.assert_eq(&dump_example(name));
}
