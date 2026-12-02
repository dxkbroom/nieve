mod builtins;
mod model;
mod module;
mod resolve;

pub use model::{SemanticModel, Symbol, SymbolKind};
pub use module::{ModuleAnalysis, analyze_module};
pub(crate) use resolve::analyze;
