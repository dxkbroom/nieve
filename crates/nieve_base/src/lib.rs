//! Leaf types shared by the Nieve frontend, language server, CLI, and future embedding hosts.
//!
//! This crate has no dependencies on parsing, analysis, or protocol crates.

mod diagnostic;
mod file_id;
pub mod position;
mod source_file;
mod vfs_path;

pub use diagnostic::Diagnostic;
pub use file_id::FileId;
pub use source_file::is_source_file;
pub use vfs_path::VfsPath;
