use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    println!(
        "cargo:rustc-env=NIEVE_COPOS={}",
        root.join("copos").display()
    );
    println!("cargo:rerun-if-changed=build.rs");
}
