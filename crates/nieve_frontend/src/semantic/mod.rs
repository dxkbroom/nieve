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
pub use import_fix::ImportFix;
pub use model::{SemanticModel, Symbol, SymbolKind};
pub use module::{ModuleAnalysis, analyze_files, analyze_package};
pub(crate) use resolve::analyze;

#[cfg(test)]
mod construction_tests;

pub(crate) fn core_input(index: usize) -> Option<(&'static crate::ParsedSource, &'static str)> {
    Some((core::parsed().get(index)?, core::SOURCES[index].1))
}
