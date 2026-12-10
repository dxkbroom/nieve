//! Stage 1: checked bodies as an owned HIR tree.
//!
//! Calls name a resolved declaration (by signature string for now), labels are
//! gone, and pipelines / trailing sugar are expected to be desugared by the
//! lowerer in `nieve_analysis`. This is not yet a package-wide index: each
//! function is lowered on its own through a per-item query.

use std::fmt::{self, Write};
use std::ops::Range;

use nieve_base::Name;
use smol_str::SmolStr;

/// One checked callable body in HIR form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirFunction {
    pub name: Name,
    pub signature: String,
    pub parameters: Vec<HirParam>,
    pub body: HirExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirParam {
    pub name: Option<Name>,
    pub label: Option<Name>,
    pub mutable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirExpr {
    pub span: Range<usize>,
    pub kind: HirExprKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirExprKind {
    Literal(HirLiteral),
    Local(Name),
    Block {
        statements: Vec<HirStmt>,
        tail: Option<Box<HirExpr>>,
    },
    If {
        condition: Box<HirExpr>,
        then_branch: Box<HirExpr>,
        else_branch: Option<Box<HirExpr>>,
    },
    /// Resolved call: `target` is the checker signature of the callee.
    Call {
        target: String,
        arguments: Vec<HirExpr>,
        /// Effect labels carried at the call site (`suspend`, `throws …`, …).
        effects: Vec<String>,
    },
    Field {
        base: Box<HirExpr>,
        name: Name,
    },
    /// Placeholders for forms the first HIR slice does not expand yet.
    Unsupported(SmolStr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirLiteral {
    Unit,
    Bool(bool),
    Int(SmolStr),
    Float(SmolStr),
    String(SmolStr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirStmt {
    Bind {
        name: Name,
        mutable: bool,
        value: HirExpr,
    },
    Assign {
        name: Name,
        value: HirExpr,
    },
    Evaluate(HirExpr),
    For {
        name: Name,
        iterable: HirExpr,
        body: HirExpr,
    },
    Unsupported(SmolStr),
}

/// Textual dump used by snapshot tests.
pub fn dump_hir(function: &HirFunction) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "fn {} {}", function.name, function.signature);
    for param in &function.parameters {
        let name = param.name.as_ref().map(|n| n.as_str()).unwrap_or("_");
        let label = param
            .label
            .as_ref()
            .map(|n| format!("{}: ", n.as_str()))
            .unwrap_or_default();
        let mutable = if param.mutable { "var " } else { "" };
        let _ = writeln!(out, "  param {mutable}{label}{name}");
    }
    dump_expr(&mut out, &function.body, 1);
    out
}

fn dump_expr(out: &mut String, expr: &HirExpr, indent: usize) {
    let pad = "  ".repeat(indent);
    match &expr.kind {
        HirExprKind::Literal(lit) => {
            let _ = writeln!(out, "{pad}{}", format_literal(lit));
        }
        HirExprKind::Local(name) => {
            let _ = writeln!(out, "{pad}local {}", name.as_str());
        }
        HirExprKind::Block { statements, tail } => {
            let _ = writeln!(out, "{pad}block");
            for stmt in statements {
                dump_stmt(out, stmt, indent + 1);
            }
            if let Some(tail) = tail {
                let _ = writeln!(out, "{pad}  tail");
                dump_expr(out, tail, indent + 2);
            }
        }
        HirExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let _ = writeln!(out, "{pad}if");
            let _ = writeln!(out, "{pad}  condition");
            dump_expr(out, condition, indent + 2);
            let _ = writeln!(out, "{pad}  then");
            dump_expr(out, then_branch, indent + 2);
            if let Some(else_branch) = else_branch {
                let _ = writeln!(out, "{pad}  else");
                dump_expr(out, else_branch, indent + 2);
            }
        }
        HirExprKind::Call {
            target,
            arguments,
            effects,
        } => {
            let effects = if effects.is_empty() {
                String::new()
            } else {
                format!(" effects=[{}]", effects.join(", "))
            };
            let _ = writeln!(out, "{pad}call {target}{effects}");
            for argument in arguments {
                dump_expr(out, argument, indent + 1);
            }
        }
        HirExprKind::Field { base, name } => {
            let _ = writeln!(out, "{pad}field {}", name.as_str());
            dump_expr(out, base, indent + 1);
        }
        HirExprKind::Unsupported(reason) => {
            let _ = writeln!(out, "{pad}unsupported {reason}");
        }
    }
}

fn dump_stmt(out: &mut String, stmt: &HirStmt, indent: usize) {
    let pad = "  ".repeat(indent);
    match stmt {
        HirStmt::Bind {
            name,
            mutable,
            value,
        } => {
            let kind = if *mutable { "var" } else { "let" };
            let _ = writeln!(out, "{pad}{kind} {}", name.as_str());
            dump_expr(out, value, indent + 1);
        }
        HirStmt::Assign { name, value } => {
            let _ = writeln!(out, "{pad}assign {}", name.as_str());
            dump_expr(out, value, indent + 1);
        }
        HirStmt::Evaluate(value) => {
            let _ = writeln!(out, "{pad}evaluate");
            dump_expr(out, value, indent + 1);
        }
        HirStmt::For {
            name,
            iterable,
            body,
        } => {
            let _ = writeln!(out, "{pad}for {}", name.as_str());
            let _ = writeln!(out, "{pad}  in");
            dump_expr(out, iterable, indent + 2);
            let _ = writeln!(out, "{pad}  body");
            dump_expr(out, body, indent + 2);
        }
        HirStmt::Unsupported(reason) => {
            let _ = writeln!(out, "{pad}unsupported {reason}");
        }
    }
}

fn format_literal(lit: &HirLiteral) -> String {
    match lit {
        HirLiteral::Unit => "literal unit".into(),
        HirLiteral::Bool(v) => format!("literal bool {v}"),
        HirLiteral::Int(v) => format!("literal int {v}"),
        HirLiteral::Float(v) => format!("literal float {v}"),
        HirLiteral::String(v) => format!("literal string {v:?}"),
    }
}

impl fmt::Display for HirFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&dump_hir(self))
    }
}
