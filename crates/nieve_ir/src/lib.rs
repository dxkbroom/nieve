//! Owned intermediate representations between checked bodies and FuseVM chunks.
//!
//! Stage 1 is [`hir`]: a typed tree with resolved call identities. Stage 2 is
//! [`ir`]: a CFG of basic blocks over typed locals. Stage 3 (chunks) lives
//! outside this crate.

pub mod hir;
pub mod ir;

pub use hir::{HirExpr, HirFunction, HirLiteral, HirParam, HirStmt, dump_hir};
pub use ir::{IrFunction, IrModule, dump_ir, lower_function};
