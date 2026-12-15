//! HIR dumps for a few `examples/ir` programs.

use std::path::{Path, PathBuf};

use expect_test::{Expect, expect};
use nieve_ir::dump_hir;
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
        dumps.push(dump_hir(&hir).replace(&format!("{}::", signature.module), ""));
    }
    dumps.sort();
    dumps.join("---\n")
}

#[test]
fn hello_hir() {
    check(
        "hello.nv",
        expect![[r#"
            fn main function() -> Int
              block
                tail
                  literal int 42
        "#]],
    );
}

#[test]
fn double_hir() {
    check(
        "double.nv",
        expect![[r#"
            fn double function(_ n: Int) -> Int
              param n
              block
                tail
                  call intrinsic int64.add
                    local n
                    local n
            ---
            fn main function() -> Int
              block
                tail
                  call fn double#Function:0
                    literal int 21
        "#]],
    );
}

#[test]
fn branch_hir() {
    check(
        "branch.nv",
        expect![[r#"
            fn main function() -> Int
              block
                tail
                  call intrinsic int64.add
                    call fn pick#Function:0
                      literal bool true
                    call fn pick#Function:0
                      literal bool false
            ---
            fn pick function(_ flag: Bool) -> Int
              param flag
              block
                tail
                  if
                    condition
                      local flag
                    then
                      block
                        tail
                          literal int 1
                    else
                      block
                        tail
                          literal int 0
        "#]],
    );
}

fn check(name: &str, expected: Expect) {
    expected.assert_eq(&dump_example(name));
}
