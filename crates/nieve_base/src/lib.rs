//! Leaf types shared by the Nieve frontend, language server, CLI, and future embedding hosts.
//!
//! [`Name`] and [`Symbol`] follow rust-analyzer: identifiers are interned once per process so
//! analysis results own their names without borrowing source text.
//!
//! This crate has no dependencies on parsing, analysis, or protocol crates.

mod diagnostic;
mod file_id;
mod name;
pub mod position;
mod source_file;
mod symbol;
mod vfs_path;

pub use diagnostic::{Diagnostic, Severity};
pub use file_id::FileId;
pub use name::Name;
pub use source_file::is_source_file;
pub use symbol::Symbol;
pub use vfs_path::VfsPath;
