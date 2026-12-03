mod builtins;
mod constant_name;
pub(crate) mod core;
mod def_key;
mod effects;
mod import_fix;
mod imports;
mod inference;
mod literals;
pub(crate) mod model;
mod module;
mod operations;
mod prelude;
mod records;
mod resolve;
mod signature;
mod source_text;
mod types;

pub(crate) use builtins::CoreTypes;
pub use constant_name::ConstantNameFix;
pub(crate) use core::CoreLibrary;
pub use core::{BundledPackage, BundledSource, bundled_package};
pub use import_fix::ImportFix;
pub use model::{CallFix, InferredThrows, SemanticModel, Symbol, SymbolKind};
pub use module::{ModuleAnalysis, ModuleOrigin, PackageOrigin, analyze_files};
#[cfg(test)]
pub(crate) use module::{PackageManifests, analyze_package, analyze_package_with_manifests};
pub(crate) use module::{analyze_modules, module_path, with_syntax_errors};
pub(crate) use resolve::{PackageScope, analyze, analyze_scope};
pub(crate) use signature::ScopeKeys;
pub use signature::{
    CallableKey, CallableKind, FieldData, FunctionSignature, ModuleScope, ParameterSignature,
    StructData, StructKey,
};
pub(crate) use source_text::SourceText;
pub(crate) use types::EffectSet;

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

#[cfg(test)]
mod ownership_tests {
    use crate::SourceAnalysis as _;
    use crate::{FileId, ModuleAnalysis, SemanticModel, analyze_files, ast::SourceFile, parse};

    /// Lower and analyze a buffer that is dropped before the results are used.
    fn analyze_temporary(source: String) -> (SourceFile, SemanticModel, ModuleAnalysis) {
        let parsed = parse(&source).unwrap();
        let ast = parsed.ast(&source);
        let model = parsed.semantic(&source);
        let analysis = analyze_files(&[(&parsed, &source)]);
        drop(source);
        (ast, model, analysis)
    }

    #[test]
    fn ast_and_analysis_outlive_the_source_text() {
        let source = "function area(width: Int, height: Int) -> Int { width }
function main() -> Int { area(width: 2, height: missing) }"
            .to_owned();
        let call = source.rfind("area").unwrap();
        let (ast, model, analysis) = analyze_temporary(source);

        assert_eq!(ast.functions[0].name.as_ref().unwrap().text, "area");
        assert_eq!(ast.functions[0].parameters.len(), 2);
        let codes: Vec<_> = analysis
            .diagnostics(FileId::new(0))
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect();
        assert_eq!(codes, ["nv::semantic::unknown_name"]);
        let symbol = model.symbol_at(call).unwrap();
        assert!(symbol.signature.contains("area(width: Int, height: Int)"));
    }

    #[test]
    fn identifiers_are_interned_once() {
        let source = "function f(value: Int) -> Int { value }";
        let ast = parse(source).unwrap().ast(source);
        let other = parse(source).unwrap().ast(source);
        let name = |ast: &SourceFile| ast.functions[0].parameters[0].binding.clone().unwrap().text;
        assert_eq!(name(&ast), name(&other));
        assert!(std::ptr::eq(name(&ast).as_str(), name(&other).as_str()));
    }
}

#[cfg(test)]
mod def_key_tests {
    use super::def_key::{BodyKey, DefKey};
    use crate::SourceAnalysis as _;
    use crate::{FileId, analyze_files, parse};
    use indoc::formatdoc;

    const AREA: &str = "function area(width: Int) -> Int {
    let doubled = width
    doubled
}
function main() -> Int { area(width: 2) }";

    /// Keys of `area`, its parameter, its local, and the call's target, in `source`.
    fn keys(prefix: &str) -> [DefKey; 4] {
        let source = format!("{prefix}{AREA}");
        let parsed = parse(&source).unwrap();
        let analysis = analyze_files(&[(&parsed, &source)]);
        let model = analysis.model(0);
        let at = |needle: &str, nth: usize| {
            let offset = source.match_indices(needle).nth(nth).unwrap().0;
            model.occurrence_at(offset).unwrap().0
        };
        let start = prefix.len();
        [
            at("area", 0),
            at("width", 0),
            model
                .occurrence_at(start + AREA.find("doubled").unwrap())
                .unwrap()
                .0,
            model
                .occurrence_at(start + AREA.rfind("area").unwrap())
                .unwrap()
                .0,
        ]
    }

    #[test]
    fn keys_survive_inserting_an_unrelated_function_above() {
        let before = keys("");
        let after = keys("function helper() -> Int { 1 }\n");
        assert_eq!(before, after);
        let [area, width, doubled, call] = before;
        let DefKey::Function(function) = area else {
            panic!("expected a function key, found {area:?}");
        };
        assert_eq!(function.file, FileId::new(0));
        assert_eq!(function.name, "area");
        assert_eq!(function.overload, 0);
        assert_eq!(
            width,
            DefKey::Parameter {
                owner: function,
                index: 0
            }
        );
        assert_eq!(
            doubled,
            DefKey::Local {
                owner: BodyKey::Function(function),
                index: 0
            }
        );
        assert_eq!(call, area);
    }

    #[test]
    fn renaming_a_function_keeps_resolution() {
        let source = formatdoc! {r#"
            function helper() -> Int {{ 1 }}
            {AREA}"#};
        let parsed = parse(&source).unwrap();
        let offset = source.find("area").unwrap();
        let spans = parsed
            .semantic(&source)
            .rename_spans(&source, offset, "surface");
        assert_eq!(spans.map(|spans| spans.len()), Some(2));
        let local = source.find("doubled").unwrap();
        let spans = parsed
            .semantic(&source)
            .rename_spans(&source, local, "twice");
        assert_eq!(spans.map(|spans| spans.len()), Some(2));
    }
}
