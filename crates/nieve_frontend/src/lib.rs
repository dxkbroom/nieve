mod diagnostic;
pub mod documentation;
mod syntax;

pub use diagnostic::Diagnostic;
pub use syntax::{
    CallSignature, Completion, CompletionEdit, Highlight, HighlightKind, KeywordDocumentation,
    ParameterTypeHint, ParsedSource, Symbol, SymbolKind, ast, parse,
};
