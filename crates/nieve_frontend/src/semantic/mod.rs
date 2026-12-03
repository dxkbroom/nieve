mod builtins;
mod constant_name;
pub(crate) mod core;
mod effects;
mod import_fix;
mod imports;
mod inference;
mod literals;
pub(crate) mod model;
mod module;
mod operations;
mod records;
mod resolve;
mod types;

pub(crate) use builtins::CoreTypes;
pub use constant_name::ConstantNameFix;
pub use core::{BundledPackage, BundledSource, bundled_package};
pub use import_fix::ImportFix;
pub use model::{SemanticModel, Symbol, SymbolKind};
pub use module::{
    ModuleAnalysis, PackageManifests, analyze_files, analyze_package,
    analyze_package_with_manifests,
};
pub(crate) use resolve::analyze;

#[cfg(test)]
mod construction_tests;

#[cfg(test)]
mod purity_tests {
    /// Analysis takes sources and manifests as inputs; only discovery code reads the disk.
    #[test]
    fn semantic_analysis_does_not_touch_the_filesystem() {
        let mut pending =
            vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/semantic")];
        let mut files = Vec::new();
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        assert!(files.len() > 10);
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy();
            if name.ends_with("_tests.rs") || name == "mod.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for forbidden in [
                "fs::",
                ".is_file()",
                ".is_dir()",
                ".exists()",
                "canonicalize",
            ] {
                assert!(
                    !text.contains(forbidden),
                    "{} uses `{forbidden}`",
                    path.display()
                );
            }
        }
    }
}
