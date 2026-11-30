mod diagnostic;
mod syntax;

pub use diagnostic::Diagnostic;
pub use syntax::{
    Completion, Highlight, HighlightKind, ParsedSource, Symbol, SymbolKind, ast, parse,
};
