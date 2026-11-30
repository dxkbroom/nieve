mod diagnostic;
mod syntax;

pub use diagnostic::Diagnostic;
pub use syntax::Symbol;
pub use syntax::{ParsedSource, parse};
