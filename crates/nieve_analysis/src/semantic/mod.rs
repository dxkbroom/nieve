mod attribute_render;
mod attributes;
mod binding_fix;
mod builtins;
mod constant_name;
pub(crate) mod contracts;
pub(crate) mod core;
mod def_key;
mod effects;
mod hir_lower;
mod import_fix;
mod imports;
mod inference;
mod lang;
mod lints;
pub(crate) mod literals;
pub(crate) mod model;
mod module;
mod operations;
mod prelude;
mod records;
mod resolve;
mod scope;
mod signature;
mod source_text;
mod test_discovery;
mod throws_fix;
mod types;

pub(crate) use lang::Role;
pub(crate) use resolve::{
    AttributeCompletion, AttributeDeclarationInfo, AttributeIndex, AttributeParameterCompletion,
    AttributeTarget, check_attribute_uses, empty_model,
};
pub(crate) mod constant;
pub use binding_fix::BindingFix;
pub(crate) use builtins::{BuiltinTypeInfo, CoreTypes};
pub use constant_name::ConstantNameFix;
pub(crate) use core::CoreLibrary;
pub use core::{BundledPackage, BundledSource, bundled_package};
pub(crate) use def_key::{BodyKey, DefKey, ItemKey, ItemKind};
pub(crate) use effects::{CallTarget, Delegations, ProjectedBodyForDiagnostics};
pub(crate) use hir_lower::lower_function as lower_hir_function;
pub use import_fix::ImportFix;
pub(crate) use lang::{LangItem, OperationRole, ReferenceKind};
pub(crate) use lints::allows_without_effect;
pub(crate) use lints::apply_levels as apply_lint_levels;
pub(crate) use model::{AttributeRetention, AttributeValue};
pub use model::{CallFix, InferredThrows, SemanticModel, Symbol, SymbolKind};
pub use module::{ModuleAnalysis, ModuleOrigin, PackageOrigin, Speculation};
pub(crate) use module::{module_path, normalize, with_syntax_errors};
pub(crate) use operations::Candidates;
pub(crate) use records::{EnumShape, TypeLookup, VariantShapePayload};
pub(crate) use resolve::traits::{Bounds, Conformance};
pub(crate) use resolve::{
    AttributeCompilation, compile_literal_body, compile_runtime_body, evaluation_diagnostic,
    expression_span, host_forwarding_program,
};
pub(crate) use resolve::{
    MethodOwner, NodePath, PackageScope, Resolver, analyze_scope, infer_callable,
    resolve_deferred_attributes,
};
pub(crate) use scope::{LoadedImport, LoadedImports};
pub(crate) use signature::ScopeKeys;
pub use signature::{
    CallableKey, CallableKind, EnumData, EnumKey, FieldData, FunctionSignature, ModuleScope,
    ParameterSignature, StructData, StructKey, VariantData, VariantPayload,
};
pub(crate) use source_text::{SourcePiece, SourceText};
pub use test_discovery::{DiscoveredTest, TestCompanion};
pub use throws_fix::ThrowsFix;
pub(crate) use types::{EffectSet, Primitive, Type};

#[cfg(test)]
mod compose_tests;
#[cfg(test)]
mod construction_tests;
#[cfg(test)]
mod lambda_tests;
#[cfg(test)]
mod partial_tests;
#[cfg(test)]
mod pipeline_tests;
#[cfg(test)]
mod scope_tests;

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
    use crate::Code;
    use crate::test_support::Analyzed;
    use crate::{FileId, ast::SourceFile, parse};

    /// Lower and analyze a buffer that is dropped before the results are used.
    fn analyze_temporary(source: String) -> (SourceFile, Analyzed) {
        let ast = parse(&source).unwrap().ast(&source);
        let analyzed = Analyzed::source(&source);
        drop(source);
        (ast, analyzed)
    }

    #[test]
    fn ast_and_analysis_outlive_the_source_text() {
        let source = "function area(width: Int, height: Int) -> Int { width }
function main() -> Int { area(width: 2, height: missing) }"
            .to_owned();
        let call = source.rfind("area").unwrap();
        let (ast, analyzed) = analyze_temporary(source);
        let (model, analysis) = (analyzed.model(), analyzed.analysis());

        assert_eq!(ast.functions[0].name.as_ref().unwrap().text, "area");
        assert_eq!(ast.functions[0].parameters.len(), 2);
        let codes: Vec<_> = analysis
            .diagnostics(FileId::new(0))
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect();
        assert_eq!(codes, [Code::UnknownName]);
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
    use crate::FileId;
    use indoc::formatdoc;

    const AREA: &str = "function area(width: Int) -> Int {
    let doubled = width
    doubled
}
function main() -> Int { area(width: 2) }";

    /// Keys of `area`, its parameter, its local, and the call's target, in `source`.
    fn keys(prefix: &str) -> [DefKey; 4] {
        let source = format!("{prefix}{AREA}");
        let analyzed = crate::test_support::Analyzed::source(&source);
        let model = analyzed.model();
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
        let analyzed = crate::test_support::Analyzed::source(&source);
        let offset = source.find("area").unwrap();
        let spans = analyzed.rename(offset, "surface");
        assert_eq!(spans.map(|spans| spans.len()), Some(2));
        let local = source.find("doubled").unwrap();
        let spans = analyzed.rename(local, "twice");
        assert_eq!(spans.map(|spans| spans.len()), Some(2));
    }
}
