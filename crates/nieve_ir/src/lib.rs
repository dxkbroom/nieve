//! Owned intermediate representations between checked bodies and FuseVM chunks.
//!
//! Stage 1 is [`hir`]: a typed tree with resolved call identities. Stage 2 is
//! [`ir`]: a CFG of basic blocks over typed locals. Stage 3 (chunks) lives in
//! the `nieve_vm` crate.

pub mod execution;
pub mod hir;
pub mod intrinsic;
pub mod ir;

pub use hir::{
    HirExpr, HirExprKind, HirFunction, HirLiteral, HirMatchArm, HirParam, HirPattern,
    HirPatternField, HirStmt, dump_hir,
};
pub use ir::{IrBinaryOp, IrFunction, IrModule, IrOp, dump_ir, lower_function};
