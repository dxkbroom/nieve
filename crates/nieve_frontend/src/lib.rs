mod diagnostic;
pub mod documentation;
mod module_files;
mod package;
mod semantic;
mod syntax;

pub use diagnostic::Diagnostic;
pub use module_files::{is_module_source, module_files};
pub use package::{Package, is_module_directory};
pub use semantic::{ModuleAnalysis, SemanticModel, Symbol, SymbolKind, analyze_module};
pub use syntax::{
    CallSignature, CallSignatureHelp, Completion, CompletionEdit, Fold, FoldKind, Highlight,
    HighlightKind, KeywordDocumentation, ParameterTypeHint, ParsedSource, ast, parse,
};
