mod builtins;
mod constant_name;
pub(crate) mod core;
mod effects;
mod import_fix;
mod imports;
mod inference;
mod literals;
pub(crate) mod model;
mod module;
mod operations;
mod records;
mod resolve;
mod types;

pub(crate) use builtins::builtin_type_info;
pub use constant_name::ConstantNameFix;
pub use core::{BundledPackage, BundledSource, bundled_package};
pub use import_fix::ImportFix;
pub use model::{SemanticModel, Symbol, SymbolKind};
pub use module::{ModuleAnalysis, analyze_files, analyze_package};
pub(crate) use resolve::analyze;

#[cfg(test)]
mod construction_tests;
