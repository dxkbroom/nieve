//! The long-lived analysis session.
//!
//! A `Session` will own the analysis database and the file inputs, and hand out `Send`
//! snapshots for queries. This crate is a placeholder until the database lands; the CLI and
//! language server still call `nieve_analysis` directly.
