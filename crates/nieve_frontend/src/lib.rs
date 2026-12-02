mod diagnostic;
pub mod documentation;
mod package;
mod semantic;
mod source_files;
mod syntax;

pub use diagnostic::Diagnostic;
pub use package::{Package, is_source_directory};
pub use semantic::{
    ConstantNameFix, ImportFix, ModuleAnalysis, SemanticModel, Symbol, SymbolKind, analyze_files,
    analyze_package,
};
pub use source_files::{is_source_file, source_files_in_directory};
pub use syntax::{
    BuiltinTypeDocumentation, CallSignature, CallSignatureHelp, CallableDeclaration, Completion,
    CompletionEdit, Fold, FoldKind, Highlight, HighlightKind, KeywordDocumentation,
    ParameterTypeHint, ParsedSource, ast, parse,
};
