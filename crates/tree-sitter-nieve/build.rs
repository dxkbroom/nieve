use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=grammar.js");
    println!("cargo:rerun-if-changed=src/scanner.c");

    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = Command::new("tree-sitter")
        .current_dir(&out)
        .args([
            "generate",
            "--abi",
            "14",
            "--js-runtime",
            "native",
            "--output",
        ])
        .arg(&out)
        .arg(root.join("grammar.js"))
        .status()
        .expect("run tree-sitter (install the pinned tooling with mise install)");
    assert!(status.success(), "Tree-sitter parser generation failed");

    cc::Build::new()
        .include(&out)
        .file(out.join("parser.c"))
        .file(root.join("src/scanner.c"))
        .compile("tree-sitter-nieve");
}
