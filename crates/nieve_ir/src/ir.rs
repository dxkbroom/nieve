//! Stage 2: HIR lowered to a control-flow graph of typed locals.
//!
//! Error edges and suspension points are first-class. Closures are records.
//! This stage does not emit FuseVM ops.

use std::fmt::{self, Write};

use nieve_base::Name;
use smol_str::SmolStr;

use crate::hir::{
    HirExpr, HirExprKind, HirFunction, HirLiteral, HirMatchArm, HirPattern, HirPatternField,
    HirStmt,
};

/// One callable as Nieve IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrFunction {
    pub name: Name,
    pub signature: String,
    pub parameters: Vec<Name>,
    pub blocks: Vec<IrBlock>,
}

/// A group of functions (for dumps of several callables from one file).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct IrModule {
    pub functions: Vec<IrFunction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrBlock {
    pub id: u32,
    pub params: Vec<IrLocal>,
    pub ops: Vec<IrOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrLocal {
    pub name: Name,
    pub ty: SmolStr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrOp {
    Literal {
        dest: Name,
        value: HirLiteral,
    },
    Move {
        dest: Name,
        src: Name,
    },
    Call {
        dest: Option<Name>,
        target: String,
        args: Vec<Name>,
        /// Normal successor; `None` means the result stays in `dest`.
        ok: Option<u32>,
        /// Error edge; `None` means the call cannot throw in this slice.
        err: Option<u32>,
    },
    /// Integer / float op chosen from static types (D5). `ty` selects the width.
    Binary {
        dest: Name,
        op: IrBinaryOp,
        lhs: Name,
        rhs: Name,
        ty: SmolStr,
    },
    Branch {
        cond: Name,
        then_block: u32,
        else_block: u32,
    },
    Jump {
        block: u32,
        args: Vec<Name>,
    },
    Return {
        value: Option<Name>,
    },
    /// Record / closure value: destination gets a record of named fields.
    Record {
        dest: Name,
        type_name: Option<SmolStr>,
        fields: Vec<(Name, Name)>,
    },
    /// Enum variant: tag plus ordered field values.
    Variant {
        dest: Name,
        name: Name,
        fields: Vec<(Option<Name>, Name)>,
    },
    /// Homogeneous list / `Vec`.
    List {
        dest: Name,
        items: Vec<Name>,
    },
    /// Field load from a record or variant payload.
    Field {
        dest: Name,
        base: Name,
        name: Name,
    },
    /// Compare a variant's tag; then-block runs when it matches.
    MatchTag {
        scrutinee: Name,
        tag: Name,
        then_block: u32,
        else_block: u32,
    },
    /// Fuel check at function entry or loop back-edge (lowered to `Op::FuelCheck`).
    FuelCheck,
    Unsupported(SmolStr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrBinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    WrappingAdd,
    WrappingSub,
    WrappingMul,
    CheckedAdd,
    CheckedSub,
    CheckedMul,
}

/// Lower one HIR function to a small CFG. Control forms become blocks; calls
/// get an ok edge (and an err edge placeholder when effects mention `throws`).
pub fn lower_function(hir: &HirFunction) -> IrFunction {
    let mut builder = Builder::new();
    let entry = builder.new_block(Vec::new());
    builder.current = entry;
    builder.push(IrOp::FuelCheck);
    let value = builder.expr(&hir.body);
    builder.push(IrOp::Return { value });
    IrFunction {
        name: hir.name,
        signature: hir.signature.clone(),
        parameters: hir.parameters.iter().filter_map(|p| p.name).collect(),
        blocks: builder.blocks,
    }
}

struct Builder {
    blocks: Vec<IrBlock>,
    current: u32,
    next_temp: u32,
}

impl Builder {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            current: 0,
            next_temp: 0,
        }
    }

    fn new_block(&mut self, params: Vec<IrLocal>) -> u32 {
        let id = self.blocks.len() as u32;
        self.blocks.push(IrBlock {
            id,
            params,
            ops: Vec::new(),
        });
        id
    }

    fn push(&mut self, op: IrOp) {
        self.blocks[self.current as usize].ops.push(op);
    }

    fn temp(&mut self, hint: &str) -> Name {
        let index = self.next_temp;
        self.next_temp += 1;
        let label = format!("%{hint}{index}");
        Name::new(&label)
    }

    fn expr(&mut self, expr: &HirExpr) -> Option<Name> {
        match &expr.kind {
            HirExprKind::Literal(lit) => {
                let dest = self.temp("lit");
                self.push(IrOp::Literal {
                    dest,
                    value: lit.clone(),
                });
                Some(dest)
            }
            HirExprKind::Local(name) => Some(*name),
            HirExprKind::Block { statements, tail } => {
                for stmt in statements {
                    self.stmt(stmt);
                }
                match tail {
                    Some(tail) => self.expr(tail),
                    None => {
                        let dest = self.temp("unit");
                        self.push(IrOp::Literal {
                            dest,
                            value: HirLiteral::Unit,
                        });
                        Some(dest)
                    }
                }
            }
            HirExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let cond = self.expr(condition).unwrap_or_else(|| self.temp("cond"));
                let then_b = self.new_block(Vec::new());
                let else_b = self.new_block(Vec::new());
                let phi = Name::new("%phi");
                let join = self.new_block(vec![IrLocal {
                    name: phi,
                    ty: SmolStr::new_static("any"),
                }]);
                self.push(IrOp::Branch {
                    cond,
                    then_block: then_b,
                    else_block: else_b,
                });
                self.current = then_b;
                let then_v = self.expr(then_branch).unwrap_or_else(|| self.temp("then"));
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![then_v],
                });
                self.current = else_b;
                let else_v = match else_branch {
                    Some(branch) => self.expr(branch).unwrap_or_else(|| self.temp("else")),
                    None => {
                        let dest = self.temp("unit");
                        self.push(IrOp::Literal {
                            dest,
                            value: HirLiteral::Unit,
                        });
                        dest
                    }
                };
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![else_v],
                });
                self.current = join;
                Some(phi)
            }
            HirExprKind::Match { scrutinee, arms } => self.lower_match(scrutinee, arms),
            HirExprKind::Return { value } => {
                let value = value.as_ref().and_then(|value| self.expr(value));
                self.push(IrOp::Return { value });
                // Unreachable continuation temp so expression position stays typed.
                Some(self.temp("ret"))
            }
            HirExprKind::Lambda {
                parameters,
                body,
                captures,
            } => {
                let dest = self.temp("lambda");
                let mut fields = Vec::new();
                for (index, capture) in captures.iter().enumerate() {
                    fields.push((Name::new(&format!("cap{index}")), *capture));
                }
                for (index, parameter) in parameters.iter().enumerate() {
                    fields.push((Name::new(&format!("param{index}")), *parameter));
                }
                // Body is not inlined into the CFG here; chunk lowering emits a
                // sub_entry for the lambda. Record a placeholder so dumps show it.
                let _ = body;
                self.push(IrOp::Record {
                    dest,
                    type_name: Some(SmolStr::new_static("fn")),
                    fields,
                });
                Some(dest)
            }
            HirExprKind::Record { type_name, fields } => {
                let dest = self.temp("record");
                let mut lowered = Vec::new();
                for (name, value) in fields {
                    let value = self.expr(value).unwrap_or_else(|| self.temp("field"));
                    lowered.push((*name, value));
                }
                self.push(IrOp::Record {
                    dest,
                    type_name: type_name.clone(),
                    fields: lowered,
                });
                Some(dest)
            }
            HirExprKind::Variant { name, fields } => {
                let dest = self.temp("variant");
                let mut lowered = Vec::new();
                for (label, value) in fields {
                    let value = self.expr(value).unwrap_or_else(|| self.temp("field"));
                    lowered.push((*label, value));
                }
                self.push(IrOp::Variant {
                    dest,
                    name: *name,
                    fields: lowered,
                });
                Some(dest)
            }
            HirExprKind::List { items } => {
                let dest = self.temp("list");
                let items: Vec<_> = items
                    .iter()
                    .map(|item| self.expr(item).unwrap_or_else(|| self.temp("item")))
                    .collect();
                self.push(IrOp::List { dest, items });
                Some(dest)
            }
            HirExprKind::Try { body } => {
                // Force an error edge around the body expression when it is a call;
                // otherwise wrap as a call to the `try` intrinsic.
                match &body.kind {
                    HirExprKind::Call {
                        target,
                        arguments,
                        effects,
                    } => {
                        let mut effects = effects.clone();
                        if !effects.iter().any(|effect| effect.starts_with("throws")) {
                            effects.push("throws _".into());
                        }
                        self.lower_call(target, arguments, &effects)
                    }
                    _ => {
                        let value = self.expr(body)?;
                        Some(value)
                    }
                }
            }
            HirExprKind::Call {
                target,
                arguments,
                effects,
            } => {
                if let Some((op, ty)) = classify_binary(target)
                    && arguments.len() == 2
                {
                    let lhs = self.expr(&arguments[0]).unwrap_or_else(|| self.temp("lhs"));
                    let rhs = self.expr(&arguments[1]).unwrap_or_else(|| self.temp("rhs"));
                    let dest = self.temp("bin");
                    self.push(IrOp::Binary {
                        dest,
                        op,
                        lhs,
                        rhs,
                        ty,
                    });
                    return Some(dest);
                }
                self.lower_call(target, arguments, effects)
            }
            HirExprKind::Field { base, name } => {
                let base = self.expr(base).unwrap_or_else(|| self.temp("base"));
                let dest = self.temp("field");
                self.push(IrOp::Field {
                    dest,
                    base,
                    name: *name,
                });
                Some(dest)
            }
            HirExprKind::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
                None
            }
        }
    }

    fn lower_call(
        &mut self,
        target: &str,
        arguments: &[HirExpr],
        effects: &[String],
    ) -> Option<Name> {
        let args: Vec<_> = arguments
            .iter()
            .filter_map(|argument| self.expr(argument))
            .collect();
        let dest = self.temp("call");
        let throws = effects.iter().any(|effect| effect.starts_with("throws"));
        let (ok, err) = if throws {
            let ok_name = Name::new("%ok");
            let err_name = Name::new("%err");
            let ok = self.new_block(vec![IrLocal {
                name: ok_name,
                ty: SmolStr::new_static("any"),
            }]);
            let err = self.new_block(vec![IrLocal {
                name: err_name,
                ty: SmolStr::new_static("any"),
            }]);
            let resume = self.current;
            self.current = err;
            self.push(IrOp::Return {
                value: Some(err_name),
            });
            self.current = resume;
            (Some(ok), Some(err))
        } else {
            (None, None)
        };
        self.push(IrOp::Call {
            dest: Some(dest),
            target: target.to_owned(),
            args,
            ok,
            err,
        });
        if let Some(ok) = ok {
            self.current = ok;
            Some(Name::new("%ok"))
        } else {
            Some(dest)
        }
    }

    fn lower_match(&mut self, scrutinee: &HirExpr, arms: &[HirMatchArm]) -> Option<Name> {
        let scrut = self.expr(scrutinee).unwrap_or_else(|| self.temp("scrut"));
        let phi = Name::new("%match");
        let join = self.new_block(vec![IrLocal {
            name: phi,
            ty: SmolStr::new_static("any"),
        }]);
        let mut next = self.current;
        for (index, arm) in arms.iter().enumerate() {
            let arm_block = self.new_block(Vec::new());
            let fail_block = if index + 1 == arms.len() {
                // Last arm: no further fallthrough; jump to join with unit on miss
                // should be unreachable when the checker proved exhaustiveness.
                None
            } else {
                Some(self.new_block(Vec::new()))
            };
            self.current = next;
            match &arm.pattern {
                HirPattern::Wildcard | HirPattern::Bind(_) => {
                    self.push(IrOp::Jump {
                        block: arm_block,
                        args: Vec::new(),
                    });
                }
                HirPattern::Literal(lit) => {
                    let expected = self.temp("pat");
                    self.push(IrOp::Literal {
                        dest: expected,
                        value: lit.clone(),
                    });
                    let cond = self.temp("eq");
                    self.push(IrOp::Binary {
                        dest: cond,
                        op: IrBinaryOp::Eq,
                        lhs: scrut,
                        rhs: expected,
                        ty: SmolStr::new_static("any"),
                    });
                    let else_b = fail_block.unwrap_or(join);
                    self.push(IrOp::Branch {
                        cond,
                        then_block: arm_block,
                        else_block: else_b,
                    });
                }
                HirPattern::Variant { name, fields, .. } => {
                    let else_b = fail_block.unwrap_or(join);
                    self.push(IrOp::MatchTag {
                        scrutinee: scrut,
                        tag: *name,
                        then_block: arm_block,
                        else_block: else_b,
                    });
                    // Bind fields inside the arm block.
                    self.current = arm_block;
                    self.bind_variant_fields(scrut, fields);
                    if let Some(guard) = &arm.guard {
                        let cond = self.expr(guard).unwrap_or_else(|| self.temp("guard"));
                        let body_block = self.new_block(Vec::new());
                        let else_b = fail_block.unwrap_or(join);
                        self.push(IrOp::Branch {
                            cond,
                            then_block: body_block,
                            else_block: else_b,
                        });
                        self.current = body_block;
                    }
                    let value = self.expr(&arm.body).unwrap_or_else(|| self.temp("arm"));
                    self.push(IrOp::Jump {
                        block: join,
                        args: vec![value],
                    });
                    next = fail_block.unwrap_or(join);
                    continue;
                }
                HirPattern::Unsupported(reason) => {
                    self.push(IrOp::Unsupported(reason.clone()));
                    self.push(IrOp::Jump {
                        block: arm_block,
                        args: Vec::new(),
                    });
                }
            }
            self.current = arm_block;
            if let HirPattern::Bind(name) = &arm.pattern {
                self.push(IrOp::Move {
                    dest: *name,
                    src: scrut,
                });
            }
            if let Some(guard) = &arm.guard {
                let cond = self.expr(guard).unwrap_or_else(|| self.temp("guard"));
                let body_block = self.new_block(Vec::new());
                let else_b = fail_block.unwrap_or(join);
                self.push(IrOp::Branch {
                    cond,
                    then_block: body_block,
                    else_block: else_b,
                });
                self.current = body_block;
            }
            let value = self.expr(&arm.body).unwrap_or_else(|| self.temp("arm"));
            self.push(IrOp::Jump {
                block: join,
                args: vec![value],
            });
            next = fail_block.unwrap_or(join);
        }
        self.current = join;
        Some(phi)
    }

    fn bind_variant_fields(&mut self, scrut: Name, fields: &[HirPatternField]) {
        for (index, field) in fields.iter().enumerate() {
            match &field.pattern {
                HirPattern::Bind(name) => {
                    let dest = *name;
                    let field_name = field
                        .label
                        .unwrap_or_else(|| Name::new(&format!("_{index}")));
                    self.push(IrOp::Field {
                        dest,
                        base: scrut,
                        name: field_name,
                    });
                }
                HirPattern::Wildcard => {}
                other => {
                    self.push(IrOp::Unsupported(SmolStr::new(format!(
                        "nested pattern {other:?}"
                    ))));
                }
            }
        }
    }

    fn stmt(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Bind { name, value, .. } => {
                if let Some(src) = self.expr(value)
                    && src != *name
                {
                    self.push(IrOp::Move { dest: *name, src });
                }
            }
            HirStmt::Assign { name, value } => {
                if let Some(src) = self.expr(value) {
                    self.push(IrOp::Move { dest: *name, src });
                }
            }
            HirStmt::Evaluate(value) => {
                let _ = self.expr(value);
            }
            HirStmt::While { condition, body } => {
                let header = self.new_block(Vec::new());
                let body_b = self.new_block(Vec::new());
                let exit = self.new_block(Vec::new());
                self.push(IrOp::Jump {
                    block: header,
                    args: Vec::new(),
                });
                self.current = header;
                self.push(IrOp::FuelCheck);
                let cond = self.expr(condition).unwrap_or_else(|| self.temp("cond"));
                self.push(IrOp::Branch {
                    cond,
                    then_block: body_b,
                    else_block: exit,
                });
                self.current = body_b;
                let _ = self.expr(body);
                self.push(IrOp::Jump {
                    block: header,
                    args: Vec::new(),
                });
                self.current = exit;
            }
            HirStmt::For {
                name,
                iterable,
                body,
            } => {
                // Desugar to a while over a synthetic index when the iterable is
                // a list; otherwise leave an unsupported marker.
                let iter = self.expr(iterable).unwrap_or_else(|| self.temp("iter"));
                let index = self.temp("i");
                let zero = self.temp("zero");
                self.push(IrOp::Literal {
                    dest: zero,
                    value: HirLiteral::Int(SmolStr::new_static("0")),
                });
                self.push(IrOp::Move {
                    dest: index,
                    src: zero,
                });
                let len = self.temp("len");
                self.push(IrOp::Call {
                    dest: Some(len),
                    target: "intrinsic list_len".into(),
                    args: vec![iter],
                    ok: None,
                    err: None,
                });
                let header = self.new_block(Vec::new());
                let body_b = self.new_block(Vec::new());
                let exit = self.new_block(Vec::new());
                self.push(IrOp::Jump {
                    block: header,
                    args: Vec::new(),
                });
                self.current = header;
                self.push(IrOp::FuelCheck);
                let cond = self.temp("lt");
                self.push(IrOp::Binary {
                    dest: cond,
                    op: IrBinaryOp::Lt,
                    lhs: index,
                    rhs: len,
                    ty: SmolStr::new_static("Int"),
                });
                self.push(IrOp::Branch {
                    cond,
                    then_block: body_b,
                    else_block: exit,
                });
                self.current = body_b;
                self.push(IrOp::Call {
                    dest: Some(*name),
                    target: "intrinsic list_get".into(),
                    args: vec![iter, index],
                    ok: None,
                    err: None,
                });
                let _ = self.expr(body);
                let one = self.temp("one");
                self.push(IrOp::Literal {
                    dest: one,
                    value: HirLiteral::Int(SmolStr::new_static("1")),
                });
                let next = self.temp("next");
                self.push(IrOp::Binary {
                    dest: next,
                    op: IrBinaryOp::Add,
                    lhs: index,
                    rhs: one,
                    ty: SmolStr::new_static("Int"),
                });
                self.push(IrOp::Move {
                    dest: index,
                    src: next,
                });
                self.push(IrOp::Jump {
                    block: header,
                    args: Vec::new(),
                });
                self.current = exit;
            }
            HirStmt::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
            }
        }
    }
}

fn classify_binary(target: &str) -> Option<(IrBinaryOp, SmolStr)> {
    // Match checker signatures and short `fn name` forms.
    let name = binary_name(target)?;
    let op = match name {
        "add" => IrBinaryOp::Add,
        "subtract" | "sub" => IrBinaryOp::Sub,
        "multiply" | "mul" => IrBinaryOp::Mul,
        "divide" | "div" => IrBinaryOp::Div,
        "remainder" | "rem" | "modulo" => IrBinaryOp::Rem,
        "equals" | "eq" => IrBinaryOp::Eq,
        "not_equals" | "ne" => IrBinaryOp::Ne,
        "less_than" | "lt" => IrBinaryOp::Lt,
        "less_than_or_equal" | "le" => IrBinaryOp::Le,
        "greater_than" | "gt" => IrBinaryOp::Gt,
        "greater_than_or_equal" | "ge" => IrBinaryOp::Ge,
        "wrapping_add" => IrBinaryOp::WrappingAdd,
        "wrapping_subtract" | "wrapping_sub" => IrBinaryOp::WrappingSub,
        "wrapping_multiply" | "wrapping_mul" => IrBinaryOp::WrappingMul,
        "checked_add" => IrBinaryOp::CheckedAdd,
        "checked_subtract" | "checked_sub" => IrBinaryOp::CheckedSub,
        "checked_multiply" | "checked_mul" => IrBinaryOp::CheckedMul,
        _ => return None,
    };
    let ty = if target.contains("Float") {
        SmolStr::new_static("Float")
    } else {
        SmolStr::new_static("Int")
    };
    Some((op, ty))
}

fn binary_name(target: &str) -> Option<&str> {
    if let Some(rest) = target.strip_prefix("fn ") {
        return Some(rest.split_whitespace().next().unwrap_or(rest));
    }
    // `pub function add(_ self: Int, _ rhs: Int) -> Int`
    for token in ["function ", "operation "] {
        if let Some(index) = target.find(token) {
            let rest = &target[index + token.len()..];
            let name = rest.split(|c: char| c == '(' || c.is_whitespace()).next()?;
            return Some(name);
        }
    }
    None
}

/// Textual dump for snapshot tests.
pub fn dump_ir(function: &IrFunction) -> String {
    let mut out = String::new();
    let params: Vec<_> = function
        .parameters
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect();
    let _ = writeln!(
        out,
        "fn {} ({}) {}",
        function.name.as_str(),
        params.join(", "),
        function.signature
    );
    for block in &function.blocks {
        let params: Vec<_> = block
            .params
            .iter()
            .map(|local| format!("{}: {}", local.name.as_str(), local.ty))
            .collect();
        if params.is_empty() {
            let _ = writeln!(out, "bb{}:", block.id);
        } else {
            let _ = writeln!(out, "bb{}({}):", block.id, params.join(", "));
        }
        for op in &block.ops {
            dump_op(&mut out, op);
        }
    }
    out
}

fn dump_op(out: &mut String, op: &IrOp) {
    match op {
        IrOp::Literal { dest, value } => {
            let _ = writeln!(out, "  {} = {:?}", dest.as_str(), value);
        }
        IrOp::Move { dest, src } => {
            let _ = writeln!(out, "  {} = {}", dest.as_str(), src.as_str());
        }
        IrOp::Call {
            dest,
            target,
            args,
            ok,
            err,
        } => {
            let dest = dest
                .map(|name| format!("{} = ", name.as_str()))
                .unwrap_or_default();
            let args: Vec<_> = args.iter().map(|a| a.as_str().to_owned()).collect();
            let mut edges = String::new();
            if let Some(ok) = ok {
                edges.push_str(&format!(" -> ok bb{ok}"));
            }
            if let Some(err) = err {
                edges.push_str(&format!(", err bb{err}"));
            }
            let _ = writeln!(out, "  {dest}call {target}({}){edges}", args.join(", "));
        }
        IrOp::Binary {
            dest,
            op,
            lhs,
            rhs,
            ty,
        } => {
            let _ = writeln!(
                out,
                "  {} = {:?}({}: {}, {})",
                dest.as_str(),
                op,
                ty,
                lhs.as_str(),
                rhs.as_str()
            );
        }
        IrOp::Branch {
            cond,
            then_block,
            else_block,
        } => {
            let _ = writeln!(
                out,
                "  branch {} -> bb{}, bb{}",
                cond.as_str(),
                then_block,
                else_block
            );
        }
        IrOp::Jump { block, args } => {
            let args: Vec<_> = args.iter().map(|a| a.as_str().to_owned()).collect();
            let _ = writeln!(out, "  jump bb{}({})", block, args.join(", "));
        }
        IrOp::Return { value } => match value {
            Some(name) => {
                let _ = writeln!(out, "  return {}", name.as_str());
            }
            None => {
                let _ = writeln!(out, "  return");
            }
        },
        IrOp::Record {
            dest,
            type_name,
            fields,
        } => {
            let fields: Vec<_> = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", name.as_str(), value.as_str()))
                .collect();
            let ty = type_name.as_ref().map(|n| n.as_str()).unwrap_or("");
            let _ = writeln!(
                out,
                "  {} = record {ty} {{ {} }}",
                dest.as_str(),
                fields.join(", ")
            );
        }
        IrOp::Variant { dest, name, fields } => {
            let fields: Vec<_> = fields
                .iter()
                .map(|(label, value)| {
                    let label = label
                        .as_ref()
                        .map(|n| format!("{}: ", n.as_str()))
                        .unwrap_or_default();
                    format!("{label}{}", value.as_str())
                })
                .collect();
            let _ = writeln!(
                out,
                "  {} = variant {} {{ {} }}",
                dest.as_str(),
                name.as_str(),
                fields.join(", ")
            );
        }
        IrOp::List { dest, items } => {
            let items: Vec<_> = items.iter().map(|n| n.as_str().to_owned()).collect();
            let _ = writeln!(out, "  {} = list [{}]", dest.as_str(), items.join(", "));
        }
        IrOp::Field { dest, base, name } => {
            let _ = writeln!(
                out,
                "  {} = field {}.{}",
                dest.as_str(),
                base.as_str(),
                name.as_str()
            );
        }
        IrOp::MatchTag {
            scrutinee,
            tag,
            then_block,
            else_block,
        } => {
            let _ = writeln!(
                out,
                "  match_tag {} .{} -> bb{}, bb{}",
                scrutinee.as_str(),
                tag.as_str(),
                then_block,
                else_block
            );
        }
        IrOp::FuelCheck => {
            let _ = writeln!(out, "  fuel_check");
        }
        IrOp::Unsupported(reason) => {
            let _ = writeln!(out, "  unsupported {reason}");
        }
    }
}

impl fmt::Display for IrFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&dump_ir(self))
    }
}
