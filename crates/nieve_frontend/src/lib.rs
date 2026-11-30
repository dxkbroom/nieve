mod diagnostic;
mod syntax;

pub use diagnostic::Diagnostic;
pub use syntax::{
    Completion, CompletionEdit, Highlight, HighlightKind, ParameterTypeHint, ParsedSource, Symbol,
    SymbolKind, ast, parse,
};
