//! Owned intermediate representations between checked bodies and FuseVM chunks.
//!
//! Stage 1 is [`hir`]: a typed tree with resolved call identities. Stage 2 (Nieve
//! IR CFG) lands in the next stack layer. Stage 3 (chunks) lives outside this crate.

pub mod hir;

pub use hir::{HirExpr, HirFunction, HirLiteral, HirParam, HirStmt, dump_hir};
