//! Semantic analysis for Nieve: modules, name resolution, types, effects, and the editor
//! features that combine syntax with those results.
//!
//! The analysis still runs as one pass over a set of files. Salsa queries replace that pass in
//! later steps of the Session plan.

pub mod db;
mod package;
mod semantic;
mod source_files;
mod syntax;

pub use nieve_base::{Diagnostic, FileId, VfsPath};
pub use nieve_docs as documentation;
pub use package::{Package, is_source_directory};
pub use semantic::{
    BundledPackage, BundledSource, CallFix, ConstantNameFix, ImportFix, InferredThrows,
    ModuleAnalysis, ModuleOrigin, PackageManifests, PackageOrigin, SemanticModel, Symbol,
    SymbolKind, analyze_files, analyze_package, analyze_package_with_manifests, bundled_package,
};
pub use source_files::{is_source_file, source_files_in_directory};
pub use syntax::{
    BuiltinTypeDocumentation, CallSignature, CallSignatureHelp, CallableDeclaration, Completion,
    CompletionEdit, Fold, FoldKind, Highlight, HighlightKind, KeywordDocumentation,
    ParameterTypeHint, ParsedSource, SourceAnalysis, ast, parse,
};
