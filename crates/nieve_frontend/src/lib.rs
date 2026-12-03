//! Compatibility facade over the split Nieve crates.
//!
//! The language server and CLI still import from here. New code should depend on
//! `nieve_syntax`, `nieve_analysis` or `nieve_session` directly; this crate goes away once the
//! callers have moved.

pub use nieve_analysis::*;
