//! Bundled lint rules written in Rust and the runner that applies config levels.
//!
//! `nieve lint` runs the checker and then these rules. Fixes and Nieve-authored rules land in
//! later stacks.

mod config;
mod context;
mod registry;
mod rule;
mod rules;
mod run;

pub use config::{LintOptions, validate_lint_config};
pub use context::LintContext;
pub use registry::{Registry, bundled_registry};
pub use rule::{Category, FixKind, Rule, RuleLevel, Tier};
pub use run::{LintFileReport, LintReport, RunFile, run, run_file};
