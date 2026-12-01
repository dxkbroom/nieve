mod diagnostic;
pub mod documentation;
mod syntax;

pub use diagnostic::Diagnostic;
pub use syntax::{
    CallSignature, Completion, CompletionEdit, Fold, FoldKind, Highlight, HighlightKind,
    KeywordDocumentation, ParameterTypeHint, ParsedSource, Symbol, SymbolKind, ast, parse,
};
