//! Chunk dumps for `examples/ir` programs.

use std::path::{Path, PathBuf};

use expect_test::{Expect, expect};
use nieve_ir::ir::IrModule;
use nieve_ir::lower_function;
use nieve_session::Session;
use nieve_vm::{dump_chunk, lower_module};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/ir")
        .join(name)
}

fn compile_example(name: &str) -> String {
    let path = example(name);
    let path_text = path.to_string_lossy();
    let mut session = Session::new();
    let package = session
        .load_detached(path.parent().unwrap(), std::slice::from_ref(&path))
        .expect("load example");
    let snapshot = session.snapshot();
    let mut module = IrModule::default();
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
        module.functions.push(lower_function(&hir));
    }
    module
        .functions
        .sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    let compiled = lower_module(&module).expect("lower chunk");
    dump_chunk(&compiled)
}

#[test]
fn hello_chunk() {
    let dump = compile_example("hello.nv");
    assert!(
        dump.contains("FuelCheck") || dump.contains("fuel"),
        "expected FuelCheck in dump:\n{dump}"
    );
    assert!(
        dump.contains("sub_entries:") && dump.contains("main"),
        "expected main sub_entry:\n{dump}"
    );
}

#[test]
fn double_chunk() {
    let dump = compile_example("double.nv");
    assert!(
        dump.contains("double") && dump.contains("main"),
        "expected double and main:\n{dump}"
    );
    assert!(
        dump.contains("Add") || dump.contains("ExtendedWide"),
        "expected numeric or extended op:\n{dump}"
    );
}

#[test]
fn branch_chunk() {
    let dump = compile_example("branch.nv");
    assert!(
        dump.contains("JumpIfFalse") || dump.contains("Jump"),
        "expected branches:\n{dump}"
    );
}

#[test]
fn unsupported_surfaces_error() {
    // A hand-built IR with Unsupported must fail loudly.
    use nieve_base::Name;
    use nieve_ir::ir::{IrBlock, IrFunction, IrOp};
    use smol_str::SmolStr;

    let module = IrModule {
        functions: vec![IrFunction {
            name: Name::new("bad"),
            signature: "function() -> Unit".into(),
            parameters: Vec::new(),
            returns_writebacks: false,
            blocks: vec![IrBlock {
                id: 0,
                params: Vec::new(),
                ops: vec![
                    IrOp::FuelCheck,
                    IrOp::Unsupported(SmolStr::new_static("widget")),
                ],
            }],
        }],
    };
    let err = lower_module(&module).expect_err("must refuse unsupported");
    assert!(err.message.contains("widget"), "{err}");
}

// Keep expect-test import warm for future blessed dumps.
#[allow(dead_code)]
fn bless(_name: &str, _expected: Expect) {}

#[test]
fn expect_import_used() {
    let _ = expect![["ok"]];
}
