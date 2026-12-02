mod diagnostic;
pub mod documentation;
mod semantic;
mod syntax;

pub use diagnostic::Diagnostic;
pub use semantic::{SemanticModel, Symbol, SymbolKind};
pub use syntax::{
    CallSignature, CallSignatureHelp, Completion, CompletionEdit, Fold, FoldKind, Highlight,
    HighlightKind,
    KeywordDocumentation, ParameterTypeHint, ParsedSource, ast, parse,
};
