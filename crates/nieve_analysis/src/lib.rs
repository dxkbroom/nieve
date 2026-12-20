//! Semantic analysis for Nieve: modules, name resolution, types, effects, and the editor
//! features that combine syntax with those results.
//!
//! Analysis runs as salsa queries over the inputs in [`db`]: item trees, the package scope,
//! one query per body and per callable's effects, merged by `package_analysis`.

#[cfg(feature = "assembly_probe")]
pub mod assembly_probe;
mod code;
pub mod db;
mod eval;
mod package;
mod semantic;
mod source_files;
mod syntax;
#[cfg(test)]
mod test_support;

pub use code::{Code, Level};
pub use nieve_base::{Diagnostic, FileId, Severity, VfsPath};
pub use nieve_docs as documentation;
pub use package::{Package, is_source_directory};
pub use semantic::literals::string_value as decode_string_literal;
pub use semantic::{
    BindingFix, BundledPackage, BundledSource, CallFix, ConstantNameFix, DiscoveredTest, ImportFix,
    InferredThrows, ModuleAnalysis, ModuleOrigin, PackageOrigin, SemanticModel, Speculation,
    Symbol, SymbolKind, TestCompanion, ThrowsFix, bundled_package,
};
pub use source_files::{is_source_file, source_files_in_directory};
pub use syntax::{
    BuiltinTypeDocumentation, CallSignature, CallSignatureHelp, CallableDeclaration, Completion,
    CompletionEdit, Fold, FoldKind, Highlight, HighlightKind, KeywordDocumentation,
    ParameterTypeHint, ParsedSource, ast, builtin_type_documentation, parse,
};
