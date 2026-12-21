//! Stage 1: checked bodies as an owned HIR tree.
//!
//! Calls carry their resolved targets, labels are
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
    pub symbol: Name,
    pub signature: String,
    pub parameters: Vec<HirParam>,
    pub body: HirExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirParam {
    pub name: Option<Name>,
    pub label: Option<Name>,
    pub mutable: bool,
    pub default: Option<Box<HirExpr>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirExpr {
    pub span: Range<usize>,
    pub kind: HirExprKind,
}

/// A resolved call or the signature of a call the backend cannot lower yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirCallTarget {
    Function {
        symbol: Name,
        mutable: Vec<usize>,
        parameter_count: usize,
    },
    Host(Name),
    Dynamic(Name),
    Intrinsic(SmolStr),
    /// A compiler-owned query identified within this compilation.
    CompilerQuery(usize),
    Unsupported(String),
}

impl fmt::Display for HirCallTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Function { symbol, .. } => write!(formatter, "fn {symbol}"),
            Self::Host(symbol) => write!(formatter, "host {symbol}"),
            Self::Dynamic(local) => write!(formatter, "value {local}"),
            Self::Intrinsic(hook) => write!(formatter, "intrinsic {hook}"),
            Self::CompilerQuery(site) => write!(formatter, "compiler query {site}"),
            Self::Unsupported(signature) => formatter.write_str(signature),
        }
    }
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
    /// `match` with resolved arms; patterns bind locals before the arm body.
    Match {
        scrutinee: Box<HirExpr>,
        arms: Vec<HirMatchArm>,
    },
    /// Explicit `return` / `return expr` (early exit from the enclosing function).
    Return {
        value: Option<Box<HirExpr>>,
    },
    /// Lambda / function value. Captures are listed explicitly.
    Lambda {
        parameters: Vec<Name>,
        body: Box<HirExpr>,
        captures: Vec<Name>,
    },
    /// Struct / record construction: ordered named fields.
    Record {
        type_name: Option<SmolStr>,
        fields: Vec<(Name, HirExpr)>,
    },
    /// Enum variant construction: tag plus ordered fields (labels optional).
    Variant {
        name: Name,
        owner: Option<Name>,
        fields: Vec<(Option<Name>, HirExpr)>,
    },
    /// `Vec` / list literal (homogeneous; type is checked earlier).
    List {
        items: Vec<HirExpr>,
    },
    Map {
        entries: Vec<(HirExpr, HirExpr)>,
    },
    /// `try` wrapping a throwing expression: normal value or typed error edge.
    Try {
        body: Box<HirExpr>,
        expect_throw: bool,
        report: bool,
    },
    /// Call with a target supplied by the checker.
    Call {
        target: HirCallTarget,
        arguments: Vec<HirExpr>,
        /// Effect labels carried at the call site (`suspend`, `throws …`, …).
        effects: Vec<String>,
    },
    Field {
        base: Box<HirExpr>,
        name: Name,
    },
    /// Placeholders for forms this HIR slice does not expand yet.
    Unsupported(SmolStr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirMatchArm {
    pub pattern: HirPattern,
    pub guard: Option<HirExpr>,
    pub body: HirExpr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirPattern {
    Alias(Name, Box<HirPattern>),
    Wildcard,
    Bind(Name),
    Literal(HirLiteral),
    /// Variant / path pattern. `rest` means `..` ignored remaining fields.
    Variant {
        name: Name,
        owner: Option<Name>,
        fields: Vec<HirPatternField>,
        rest: bool,
    },
    Unsupported(SmolStr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirPatternField {
    pub label: Option<Name>,
    pub pattern: HirPattern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirLiteral {
    Unit,
    Function(Name),
    Omitted,
    Bool(bool),
    Int(SmolStr),
    WideUInt(u64),
    CompilerHandle(u32),
    Float(SmolStr),
    String(SmolStr),
    Char(char),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirPlace {
    pub local: Name,
    pub fields: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirIterator {
    pub open: Option<HirCallTarget>,
    pub next: HirCallTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirStmt {
    Bind {
        name: Name,
        mutable: bool,
        value: HirExpr,
    },
    Assign {
        place: HirPlace,
        value: HirExpr,
    },
    Evaluate(HirExpr),
    While {
        condition: HirExpr,
        body: HirExpr,
    },
    For {
        pattern: HirPattern,
        iterable: HirExpr,
        iterator: Option<HirIterator>,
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
        HirExprKind::Match { scrutinee, arms } => {
            let _ = writeln!(out, "{pad}match");
            let _ = writeln!(out, "{pad}  scrutinee");
            dump_expr(out, scrutinee, indent + 2);
            for arm in arms {
                let _ = writeln!(out, "{pad}  arm {}", format_pattern(&arm.pattern));
                if let Some(guard) = &arm.guard {
                    let _ = writeln!(out, "{pad}    guard");
                    dump_expr(out, guard, indent + 3);
                }
                dump_expr(out, &arm.body, indent + 2);
            }
        }
        HirExprKind::Return { value } => {
            let _ = writeln!(out, "{pad}return");
            if let Some(value) = value {
                dump_expr(out, value, indent + 1);
            }
        }
        HirExprKind::Lambda {
            parameters,
            body,
            captures,
        } => {
            let params: Vec<_> = parameters.iter().map(|n| n.as_str().to_owned()).collect();
            let caps: Vec<_> = captures.iter().map(|n| n.as_str().to_owned()).collect();
            let _ = writeln!(
                out,
                "{pad}lambda ({}) captures=[{}]",
                params.join(", "),
                caps.join(", ")
            );
            dump_expr(out, body, indent + 1);
        }
        HirExprKind::Record { type_name, fields } => {
            let ty = type_name.as_ref().map(|n| n.as_str()).unwrap_or("<anon>");
            let _ = writeln!(out, "{pad}record {ty}");
            for (name, value) in fields {
                let _ = writeln!(out, "{pad}  field {}", name.as_str());
                dump_expr(out, value, indent + 2);
            }
        }
        HirExprKind::Variant { name, fields, .. } => {
            let _ = writeln!(out, "{pad}variant {}", name.as_str());
            for (label, value) in fields {
                let label = label.as_ref().map(|n| n.as_str()).unwrap_or("_");
                let _ = writeln!(out, "{pad}  field {label}");
                dump_expr(out, value, indent + 2);
            }
        }
        HirExprKind::List { items } => {
            let _ = writeln!(out, "{pad}list");
            for item in items {
                dump_expr(out, item, indent + 1);
            }
        }
        HirExprKind::Map { entries } => {
            let _ = writeln!(out, "{pad}map");
            for (key, value) in entries {
                dump_expr(out, key, indent + 1);
                dump_expr(out, value, indent + 1);
            }
        }
        HirExprKind::Try { body, .. } => {
            let _ = writeln!(out, "{pad}try");
            dump_expr(out, body, indent + 1);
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
        HirStmt::Assign { place, value } => {
            let _ = write!(out, "{pad}assign {}", place.local);
            for field in &place.fields {
                let _ = write!(out, ".{field}");
            }
            let _ = writeln!(out);
            dump_expr(out, value, indent + 1);
        }
        HirStmt::Evaluate(value) => {
            let _ = writeln!(out, "{pad}evaluate");
            dump_expr(out, value, indent + 1);
        }
        HirStmt::While { condition, body } => {
            let _ = writeln!(out, "{pad}while");
            let _ = writeln!(out, "{pad}  condition");
            dump_expr(out, condition, indent + 2);
            let _ = writeln!(out, "{pad}  body");
            dump_expr(out, body, indent + 2);
        }
        HirStmt::For {
            pattern,
            iterable,
            iterator,
            body,
        } => {
            let _ = writeln!(out, "{pad}for {}", format_pattern(pattern));
            if let Some(iterator) = iterator {
                let _ = writeln!(out, "{pad}  next {}", iterator.next);
            }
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
        HirLiteral::Omitted => "omitted argument".into(),
        HirLiteral::Unit => "literal unit".into(),
        HirLiteral::Function(symbol) => format!("function value {symbol}"),
        HirLiteral::Bool(v) => format!("literal bool {v}"),
        HirLiteral::Int(v) => format!("literal int {v}"),
        HirLiteral::Char(v) => format!("literal char {v:?}"),
        HirLiteral::Bytes(v) => format!("literal bytes {v:?}"),
        HirLiteral::CompilerHandle(v) => format!("compiler value {v}"),
        HirLiteral::WideUInt(v) => format!("literal uint64 {v}"),
        HirLiteral::Float(v) => format!("literal float {v}"),
        HirLiteral::String(v) => format!("literal string {v:?}"),
    }
}

fn format_pattern(pattern: &HirPattern) -> String {
    match pattern {
        HirPattern::Alias(name, pattern) => format!("{name} @ {}", format_pattern(pattern)),

        HirPattern::Wildcard => "_".into(),
        HirPattern::Bind(name) => name.as_str().to_owned(),
        HirPattern::Literal(lit) => format_literal(lit),
        HirPattern::Variant {
            name, fields, rest, ..
        } => {
            let fields: Vec<_> = fields
                .iter()
                .map(|field| {
                    let label = field
                        .label
                        .as_ref()
                        .map(|n| format!("{}:", n.as_str()))
                        .unwrap_or_default();
                    format!("{label}{}", format_pattern(&field.pattern))
                })
                .collect();
            let rest = if *rest { ", .." } else { "" };
            format!(".{}({}{rest})", name.as_str(), fields.join(", "))
        }
        HirPattern::Unsupported(reason) => format!("unsupported {reason}"),
    }
}

impl fmt::Display for HirFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&dump_hir(self))
    }
}
