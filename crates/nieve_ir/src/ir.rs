//! Stage 2: HIR lowered to a control-flow graph of typed locals.
//!
//! Error edges and suspension points are first-class. Closures are records.
//! This stage does not emit FuseVM ops.

use std::fmt::{self, Write};
use std::ops::Range;

use nieve_base::Name;
use smol_str::SmolStr;

use crate::hir::{
    HirCallTarget, HirExpr, HirExprKind, HirFunction, HirIterator, HirLiteral, HirMatchArm,
    HirPattern, HirPlace, HirStmt,
};

/// One callable as Nieve IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrFunction {
    pub name: Name,
    pub signature: String,
    pub parameters: Vec<Name>,
    pub returns_writebacks: bool,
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
    /// Item-relative source spans of the operations in this block.
    pub spans: Vec<Option<Range<usize>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrLocal {
    pub name: Name,
    pub ty: SmolStr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssertionSite {
    pub kind: AssertionKind,
    pub span: Range<usize>,
    pub argument_spans: Vec<Range<usize>>,
    pub soft: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssertionKind {
    Condition,
    Equality { want_equal: bool },
    Fail,
    MissingThrow,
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
    Closure {
        dest: Name,
        symbol: Name,
        captures: Vec<Name>,
    },
    Call {
        dest: Option<Name>,
        target: HirCallTarget,
        args: Vec<Name>,
    },
    BeginCatch {
        handler: u32,
    },
    EndCatch,
    MatchFailure,
    Assertion {
        site: AssertionSite,
        arguments: Vec<Name>,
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
        owner: Option<Name>,
        fields: Vec<(Option<Name>, Name)>,
    },
    /// Homogeneous list / `Vec`.
    List {
        dest: Name,
        items: Vec<Name>,
    },
    Map {
        dest: Name,
        entries: Vec<(Name, Name)>,
    },
    /// Field load from a record or variant payload.
    Field {
        dest: Name,
        base: Name,
        name: Name,
    },
    StoreField {
        dest: Name,
        base: Name,
        name: Name,
        value: Name,
    },
    /// Compare a variant's tag; then-block runs when it matches.
    MatchTag {
        scrutinee: Name,
        tag: Name,
        owner: Option<Name>,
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

/// Lower one HIR function to a control-flow graph with explicit exception handlers.
pub fn lower_function(hir: &HirFunction) -> Vec<IrFunction> {
    let mut lifted = Vec::new();
    let function = lower_callable(hir, &mut lifted);
    lifted.insert(0, function);
    lifted
}

fn lower_callable(hir: &HirFunction, lifted: &mut Vec<IrFunction>) -> IrFunction {
    let writebacks: Vec<_> = hir
        .parameters
        .iter()
        .filter(|parameter| parameter.mutable)
        .filter_map(|parameter| parameter.name)
        .collect();
    let mut builder = Builder::new(&writebacks, hir.symbol, lifted);
    let entry = builder.new_block(Vec::new());
    builder.current = entry;
    builder.push(IrOp::FuelCheck);
    for parameter in &hir.parameters {
        if let (Some(name), Some(default)) = (parameter.name, &parameter.default) {
            builder.lower_default(name, default);
        }
    }
    let value = builder.expr(&hir.body);
    builder.emit_return(value);
    IrFunction {
        name: hir.symbol,
        signature: hir.signature.clone(),
        parameters: hir
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                parameter
                    .name
                    .unwrap_or_else(|| Name::new(&format!("%unused{index}")))
            })
            .collect(),
        returns_writebacks: !writebacks.is_empty(),
        blocks: builder.blocks,
    }
}

#[derive(Clone, Copy)]
struct InlineExit {
    block: u32,
    catch_depth: usize,
}

struct Builder<'a> {
    blocks: Vec<IrBlock>,
    current: u32,
    next_temp: u32,
    catch_depth: usize,
    inline_exit: Option<InlineExit>,
    source_span: Option<Range<usize>>,
    writebacks: &'a [Name],
    symbol: Name,
    lifted: &'a mut Vec<IrFunction>,
}

impl<'a> Builder<'a> {
    fn new(writebacks: &'a [Name], symbol: Name, lifted: &'a mut Vec<IrFunction>) -> Self {
        Self {
            blocks: Vec::new(),
            current: 0,
            next_temp: 0,
            catch_depth: 0,
            inline_exit: None,
            source_span: None,
            writebacks,
            symbol,
            lifted,
        }
    }

    fn new_block(&mut self, params: Vec<IrLocal>) -> u32 {
        let id = self.blocks.len() as u32;
        self.blocks.push(IrBlock {
            id,
            params,
            ops: Vec::new(),
            spans: Vec::new(),
        });
        id
    }

    fn push(&mut self, op: IrOp) {
        let block = &mut self.blocks[self.current as usize];
        block.ops.push(op);
        block.spans.push(self.source_span.clone());
    }

    fn temp(&mut self, hint: &str) -> Name {
        let index = self.next_temp;
        self.next_temp += 1;
        let label = format!("%{hint}{index}");
        Name::new(&label)
    }

    fn lower_default(&mut self, parameter: Name, default: &HirExpr) {
        let omitted = self.temp("omitted");
        self.push(IrOp::Call {
            dest: Some(omitted),
            target: HirCallTarget::Intrinsic("is_omitted".into()),
            args: vec![parameter],
        });
        let assign = self.new_block(Vec::new());
        let body = self.new_block(Vec::new());
        self.push(IrOp::Branch {
            cond: omitted,
            then_block: assign,
            else_block: body,
        });
        self.current = assign;
        if let Some(value) = self.expr(default) {
            self.push(IrOp::Move {
                dest: parameter,
                src: value,
            });
        }
        self.push(IrOp::Jump {
            block: body,
            args: Vec::new(),
        });
        self.current = body;
    }

    fn emit_return(&mut self, value: Option<Name>) {
        if self.writebacks.is_empty() {
            self.push(IrOp::Return { value });
        } else {
            let value = value.unwrap_or_else(|| self.unit_value());
            let dest = self.temp("writeback");
            let items = std::iter::once(value)
                .chain(self.writebacks.iter().copied())
                .collect();
            self.push(IrOp::List { dest, items });
            self.push(IrOp::Return { value: Some(dest) });
        }
    }

    fn expr(&mut self, expr: &HirExpr) -> Option<Name> {
        let previous = self.source_span.replace(expr.span.clone());
        let result = self.lower_expr(expr);
        self.source_span = previous;
        result
    }

    fn lower_expr(&mut self, expr: &HirExpr) -> Option<Name> {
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
                for _ in 0..self.catch_depth {
                    self.push(IrOp::EndCatch);
                }
                self.emit_return(value);
                // Unreachable continuation temp so expression position stays typed.
                Some(self.temp("ret"))
            }
            HirExprKind::Give { value } => {
                let value = value.as_ref().and_then(|value| self.expr(value));
                if let Some(exit) = self.inline_exit {
                    let value = value.unwrap_or_else(|| self.unit_value());
                    for _ in exit.catch_depth..self.catch_depth {
                        self.push(IrOp::EndCatch);
                    }
                    self.push(IrOp::Jump {
                        block: exit.block,
                        args: vec![value],
                    });
                } else {
                    for _ in 0..self.catch_depth {
                        self.push(IrOp::EndCatch);
                    }
                    self.emit_return(value);
                }
                Some(self.temp("give"))
            }
            HirExprKind::InlineLambda { body } => {
                let result = self.temp("given");
                let join = self.new_block(vec![IrLocal {
                    name: result,
                    ty: SmolStr::new_static("any"),
                }]);
                let previous = self.inline_exit.replace(InlineExit {
                    block: join,
                    catch_depth: self.catch_depth,
                });
                let value = self.expr(body).unwrap_or_else(|| self.unit_value());
                self.inline_exit = previous;
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![value],
                });
                self.current = join;
                Some(result)
            }
            HirExprKind::Lambda {
                parameters,
                body,
                captures,
            } => {
                let dest = self.temp("lambda");
                let symbol = Name::new(&format!("{}::{dest}", self.symbol));
                let function = HirFunction {
                    name: symbol,
                    symbol,
                    signature: "lambda".into(),
                    parameters: parameters
                        .iter()
                        .chain(captures)
                        .map(|name| crate::hir::HirParam {
                            name: Some(*name),
                            label: None,
                            default: None,
                            mutable: false,
                        })
                        .collect(),
                    body: (**body).clone(),
                };
                let function = lower_callable(&function, self.lifted);
                self.lifted.push(function);
                if captures.is_empty() {
                    self.push(IrOp::Literal {
                        dest,
                        value: HirLiteral::Function(symbol),
                    });
                } else {
                    self.push(IrOp::Closure {
                        dest,
                        symbol,
                        captures: captures.clone(),
                    });
                }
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
            HirExprKind::Variant {
                name,
                owner,
                fields,
            } => {
                let dest = self.temp("variant");
                let mut lowered = Vec::new();
                for (label, value) in fields {
                    let value = self.expr(value).unwrap_or_else(|| self.temp("field"));
                    lowered.push((*label, value));
                }
                self.push(IrOp::Variant {
                    dest,
                    name: *name,
                    owner: *owner,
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
            HirExprKind::Map { entries } => {
                let mut lowered = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    lowered.push((self.expr(key)?, self.expr(value)?));
                }
                let dest = self.temp("map");
                self.push(IrOp::Map {
                    dest,
                    entries: lowered,
                });
                Some(dest)
            }
            HirExprKind::Try {
                body,
                expect_throw,
                report,
            } => self.lower_try(body, *expect_throw, *report, &expr.span),
            HirExprKind::Call {
                target, arguments, ..
            } => {
                if let HirCallTarget::Intrinsic(hook) = target {
                    let (kind, soft) = match hook.as_str() {
                        "test.assert" => (Some(AssertionKind::Condition), false),
                        "test.check" => (Some(AssertionKind::Condition), true),
                        "test.assert_eq" => {
                            (Some(AssertionKind::Equality { want_equal: true }), false)
                        }
                        "test.check_eq" => {
                            (Some(AssertionKind::Equality { want_equal: true }), true)
                        }
                        "test.assert_ne" => {
                            (Some(AssertionKind::Equality { want_equal: false }), false)
                        }
                        "test.check_ne" => {
                            (Some(AssertionKind::Equality { want_equal: false }), true)
                        }
                        "test.fail" => (Some(AssertionKind::Fail), false),
                        _ => (None, false),
                    };
                    if let Some(kind) = kind {
                        return self.lower_assertion(kind, soft, arguments, &expr.span);
                    }
                }
                if let HirCallTarget::Intrinsic(hook) = target
                    && matches!(
                        hook.as_str(),
                        "option.is_some"
                            | "option.is_none"
                            | "option.unwrap_or"
                            | "option.or_throw"
                            | "result.unwrap_or"
                            | "result.or_throw"
                            | "result.or_throw_report"
                    )
                {
                    return self.lower_outcome_intrinsic(hook, arguments);
                }
                if let HirCallTarget::Intrinsic(hook) = target
                    && matches!(
                        hook.as_str(),
                        "result.map_err" | "result.map" | "option.map"
                    )
                {
                    return self.lower_map_variant(hook, arguments);
                }
                if let HirCallTarget::Intrinsic(hook) = target
                    && hook == "type.widen"
                    && let [argument] = arguments.as_slice()
                {
                    return self.expr(argument);
                }
                if let HirCallTarget::Intrinsic(hook) = target
                    && matches!(
                        hook.as_str(),
                        "string_builder.append"
                            | "string_builder.append_char"
                            | "string_builder.clear"
                            | "collection.push"
                    )
                {
                    let Some(receiver) = arguments.first().and_then(hir_place) else {
                        self.push(IrOp::Unsupported(
                            "intrinsic receiver is not writable".into(),
                        ));
                        return None;
                    };
                    let updated = self.lower_call(target, arguments)?;
                    self.store_place(&receiver, updated);
                    let dest = self.temp("unit");
                    self.push(IrOp::Literal {
                        dest,
                        value: HirLiteral::Unit,
                    });
                    return Some(dest);
                }
                if let HirCallTarget::Intrinsic(hook) = target
                    && let Some((op, ty)) = classify_binary(hook)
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
                self.lower_call(target, arguments)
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
            HirExprKind::Extension(extension) => match *extension {},
            HirExprKind::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
                None
            }
        }
    }

    fn lower_map_variant(&mut self, hook: &str, arguments: &[HirExpr]) -> Option<Name> {
        let [receiver, transform] = arguments else {
            return None;
        };
        let receiver = self.expr(receiver)?;
        let transform = self.expr(transform)?;
        let failure = self.new_block(Vec::new());
        let success = self.new_block(Vec::new());
        let result = self.temp("mapped_result");
        let join = self.new_block(vec![IrLocal {
            name: result,
            ty: "any".into(),
        }]);
        let error = Name::new(match hook {
            "option.map" => "Some",
            "result.map" => "Ok",
            _ => "Err",
        });
        self.push(IrOp::MatchTag {
            scrutinee: receiver,
            tag: error,
            owner: None,
            then_block: failure,
            else_block: success,
        });
        self.current = failure;
        let value = self.variant_payload(receiver);
        let mapped = self.temp("mapped_error");
        self.push(IrOp::Call {
            dest: Some(mapped),
            target: HirCallTarget::Dynamic(transform),
            args: vec![value],
        });
        let failure = self.temp("err");
        self.push(IrOp::Variant {
            dest: failure,
            name: error,
            owner: None,
            fields: vec![(None, mapped)],
        });
        self.push(IrOp::Jump {
            block: join,
            args: vec![failure],
        });
        self.current = success;
        self.push(IrOp::Jump {
            block: join,
            args: vec![receiver],
        });
        self.current = join;
        Some(result)
    }

    fn lower_outcome_intrinsic(&mut self, hook: &str, arguments: &[HirExpr]) -> Option<Name> {
        let (receiver, fallback) = arguments.split_first()?;
        let receiver = self.expr(receiver)?;
        let fallback = match fallback {
            [argument] => Some(self.expr(argument)?),
            _ => None,
        };
        let success = self.new_block(Vec::new());
        let failure = self.new_block(Vec::new());
        let result = self.temp("outcome");
        let join = self.new_block(vec![IrLocal {
            name: result,
            ty: "any".into(),
        }]);
        let desired = match hook {
            "option.is_none" => "None",
            "result.unwrap_or" | "result.or_throw" | "result.or_throw_report" => "Ok",
            _ => "Some",
        };
        self.push(IrOp::MatchTag {
            scrutinee: receiver,
            tag: Name::new(desired),
            owner: None,
            then_block: success,
            else_block: failure,
        });
        let predicate = matches!(hook, "option.is_some" | "option.is_none");
        self.current = success;
        let value = if predicate {
            self.bool_value(true)
        } else {
            self.variant_payload(receiver)
        };
        self.push(IrOp::Jump {
            block: join,
            args: vec![value],
        });

        self.current = failure;
        let value = match hook {
            "option.is_some" | "option.is_none" => self.bool_value(false),
            "option.unwrap_or" | "result.unwrap_or" => fallback?,
            "option.or_throw" | "result.or_throw" | "result.or_throw_report" => {
                let error = fallback.unwrap_or_else(|| self.variant_payload(receiver));
                self.push(IrOp::Call {
                    dest: None,
                    target: HirCallTarget::Intrinsic(if hook == "result.or_throw_report" {
                        "control.throw_report".into()
                    } else {
                        "control.throw".into()
                    }),
                    args: vec![error],
                });
                self.unit_value()
            }
            _ => unreachable!("checked outcome hook"),
        };
        self.push(IrOp::Jump {
            block: join,
            args: vec![value],
        });
        self.current = join;
        Some(result)
    }

    fn bool_value(&mut self, value: bool) -> Name {
        let dest = self.temp("bool");
        self.push(IrOp::Literal {
            dest,
            value: HirLiteral::Bool(value),
        });
        dest
    }

    fn variant_payload(&mut self, base: Name) -> Name {
        let dest = self.temp("payload");
        self.push(IrOp::Field {
            dest,
            base,
            name: Name::new("_0"),
        });
        dest
    }

    fn lower_call(&mut self, target: &HirCallTarget, arguments: &[HirExpr]) -> Option<Name> {
        let mut args = Vec::with_capacity(arguments.len());
        for argument in arguments {
            args.push(self.expr(argument)?);
        }
        let dest = self.temp("call");
        self.push(IrOp::Call {
            dest: Some(dest),
            target: target.clone(),
            args,
        });
        if let HirCallTarget::Function { mutable, .. } = target
            && !mutable.is_empty()
        {
            let result = self.list_element(dest, 0);
            for (index, slot) in mutable.iter().enumerate() {
                let Some(place) = arguments.get(*slot).and_then(hir_place) else {
                    self.push(IrOp::Unsupported(
                        "var argument is not a writable place".into(),
                    ));
                    return None;
                };
                let updated = self.list_element(dest, index + 1);
                self.store_place(&place, updated);
            }
            Some(result)
        } else {
            Some(dest)
        }
    }

    fn list_element(&mut self, list: Name, position: usize) -> Name {
        let index = self.temp("index");
        self.push(IrOp::Literal {
            dest: index,
            value: HirLiteral::Int(position.to_string().into()),
        });
        let dest = self.temp("element");
        self.push(IrOp::Call {
            dest: Some(dest),
            target: HirCallTarget::Intrinsic("list_get".into()),
            args: vec![list, index],
        });
        dest
    }

    fn lower_assertion(
        &mut self,
        kind: AssertionKind,
        soft: bool,
        arguments: &[HirExpr],
        span: &Range<usize>,
    ) -> Option<Name> {
        let site = AssertionSite {
            kind,
            span: span.clone(),
            argument_spans: arguments
                .iter()
                .map(|argument| argument.span.clone())
                .collect(),
            soft,
        };
        if kind == AssertionKind::Condition {
            let (condition, message) = arguments.split_first()?;
            let mut operands = Vec::new();
            let message = match message {
                [message] => self.expr(message)?,
                _ => self.unit_value(),
            };
            operands.push(message);
            let condition_value = self.expr(condition)?;
            let failed = self.new_block(Vec::new());
            let done = self.new_block(Vec::new());
            self.push(IrOp::Branch {
                cond: condition_value,
                then_block: done,
                else_block: failed,
            });
            self.current = failed;
            if let HirExprKind::Call { arguments, .. } = &condition.kind {
                for argument in arguments {
                    operands.push(self.expr(argument)?);
                }
            }
            self.push(IrOp::Assertion {
                site,
                arguments: operands,
            });
            self.push(IrOp::Jump {
                block: done,
                args: Vec::new(),
            });
            self.current = done;
        } else {
            let operands = arguments
                .iter()
                .map(|argument| self.expr(argument))
                .collect::<Option<_>>()?;
            self.push(IrOp::Assertion {
                site,
                arguments: operands,
            });
        }
        Some(self.unit_value())
    }

    fn unit_value(&mut self) -> Name {
        let dest = self.temp("unit");
        self.push(IrOp::Literal {
            dest,
            value: HirLiteral::Unit,
        });
        dest
    }

    fn lower_try(
        &mut self,
        body: &HirExpr,
        expect_throw: bool,
        report: bool,
        span: &Range<usize>,
    ) -> Option<Name> {
        let error = self.temp("thrown");
        let handler = self.new_block(vec![IrLocal {
            name: error,
            ty: SmolStr::new_static("any"),
        }]);
        let result = self.temp("result");
        let join = self.new_block(vec![IrLocal {
            name: result,
            ty: SmolStr::new_static("any"),
        }]);
        self.push(IrOp::BeginCatch { handler });
        self.catch_depth += 1;
        let value = self.expr(body);
        self.catch_depth -= 1;
        self.push(IrOp::EndCatch);
        if expect_throw {
            self.push(IrOp::Assertion {
                site: AssertionSite {
                    kind: AssertionKind::MissingThrow,
                    span: span.clone(),
                    argument_spans: Vec::new(),
                    soft: false,
                },
                arguments: Vec::new(),
            });
            let unit = self.unit_value();
            self.push(IrOp::Jump {
                block: join,
                args: vec![unit],
            });
            self.current = handler;
            let error = self.caught_value(error, false);
            self.push(IrOp::Jump {
                block: join,
                args: vec![error],
            });
            self.current = join;
            return Some(result);
        }
        if let Some(value) = value {
            let success = self.temp("ok");
            self.push(IrOp::Variant {
                dest: success,
                name: Name::new("Ok"),
                owner: None,
                fields: vec![(None, value)],
            });
            self.push(IrOp::Jump {
                block: join,
                args: vec![success],
            });
        }
        self.current = handler;
        let error = self.caught_value(error, report);
        let failure = self.temp("err");
        self.push(IrOp::Variant {
            dest: failure,
            name: Name::new("Err"),
            owner: None,
            fields: vec![(None, error)],
        });
        self.push(IrOp::Jump {
            block: join,
            args: vec![failure],
        });
        self.current = join;
        Some(result)
    }

    fn caught_value(&mut self, error: Name, report: bool) -> Name {
        let value = self.temp("caught");
        self.push(IrOp::Call {
            dest: Some(value),
            target: HirCallTarget::Intrinsic(if report {
                "report.ensure".into()
            } else {
                "report.unwrap".into()
            }),
            args: vec![error],
        });
        value
    }

    fn lower_match(&mut self, scrutinee: &HirExpr, arms: &[HirMatchArm]) -> Option<Name> {
        let scrutinee = self.expr(scrutinee)?;
        let result = self.temp("match");
        let join = self.new_block(vec![IrLocal {
            name: result,
            ty: SmolStr::new_static("any"),
        }]);
        for arm in arms {
            let enter = self.new_block(Vec::new());
            let failure = self.new_block(Vec::new());
            self.test_pattern(scrutinee, &arm.pattern, enter, failure);
            self.current = enter;
            if let Some(guard) = &arm.guard {
                let condition = self.expr(guard)?;
                let body = self.new_block(Vec::new());
                self.push(IrOp::Branch {
                    cond: condition,
                    then_block: body,
                    else_block: failure,
                });
                self.current = body;
            }
            if let Some(value) = self.expr(&arm.body) {
                self.push(IrOp::Jump {
                    block: join,
                    args: vec![value],
                });
            }
            self.current = failure;
        }
        self.push(IrOp::MatchFailure);
        self.current = join;
        Some(result)
    }

    fn test_pattern(&mut self, value: Name, pattern: &HirPattern, success: u32, failure: u32) {
        match pattern {
            HirPattern::Alias(name, pattern) => {
                self.push(IrOp::Move {
                    dest: *name,
                    src: value,
                });
                self.test_pattern(value, pattern, success, failure);
            }
            HirPattern::Bind(name) => {
                self.push(IrOp::Move {
                    dest: *name,
                    src: value,
                });
                self.push(IrOp::Jump {
                    block: success,
                    args: Vec::new(),
                });
            }
            HirPattern::Wildcard => {
                self.push(IrOp::Jump {
                    block: success,
                    args: Vec::new(),
                });
            }
            HirPattern::Literal(literal) => {
                let expected = self.temp("pattern");
                self.push(IrOp::Literal {
                    dest: expected,
                    value: literal.clone(),
                });
                let equal = self.temp("matches");
                self.push(IrOp::Call {
                    dest: Some(equal),
                    target: HirCallTarget::Intrinsic("pattern.equals".into()),
                    args: vec![value, expected],
                });
                self.push(IrOp::Branch {
                    cond: equal,
                    then_block: success,
                    else_block: failure,
                });
            }
            HirPattern::Variant {
                name,
                owner,
                fields,
                ..
            } => {
                let then_block = if fields.is_empty() {
                    success
                } else {
                    self.new_block(Vec::new())
                };
                self.push(IrOp::MatchTag {
                    scrutinee: value,
                    tag: *name,
                    owner: *owner,
                    then_block,
                    else_block: failure,
                });
                if fields.is_empty() {
                    return;
                }
                self.current = then_block;
                for (index, field) in fields.iter().enumerate() {
                    let name = field
                        .label
                        .unwrap_or_else(|| Name::new(&format!("_{index}")));
                    let part = self.temp("pattern_field");
                    self.push(IrOp::Field {
                        dest: part,
                        base: value,
                        name,
                    });
                    let next = if index + 1 == fields.len() {
                        success
                    } else {
                        self.new_block(Vec::new())
                    };
                    self.test_pattern(part, &field.pattern, next, failure);
                    self.current = next;
                }
            }
            HirPattern::Extension(extension) => match *extension {},
            HirPattern::Unsupported(reason) => {
                self.push(IrOp::Unsupported(reason.clone()));
            }
        }
    }

    fn store_place(&mut self, place: &HirPlace, value: Name) {
        let mut bases = Vec::new();
        let mut base = place.local;
        if let Some((last, parents)) = place.fields.split_last() {
            for field in parents {
                bases.push((base, *field));
                let child = self.temp("field");
                self.push(IrOp::Field {
                    dest: child,
                    base,
                    name: *field,
                });
                base = child;
            }
            bases.push((base, *last));
        }
        let mut value = value;
        for (base, field) in bases.into_iter().rev() {
            let updated = self.temp("store");
            self.push(IrOp::StoreField {
                dest: updated,
                base,
                name: field,
                value,
            });
            value = updated;
        }
        self.push(IrOp::Move {
            dest: place.local,
            src: value,
        });
    }

    fn lower_iterator_for(
        &mut self,
        pattern: &HirPattern,
        iterable: &HirExpr,
        protocol: &HirIterator,
        body: &HirExpr,
    ) -> Option<()> {
        let iterable_value = self.expr(iterable)?;
        let iterable_local = HirExpr {
            span: iterable.span.clone(),
            kind: HirExprKind::Local(iterable_value),
        };
        let initial = match &protocol.open {
            Some(open) => self.lower_call(open, &[iterable_local])?,
            None => iterable_value,
        };
        let state = self.temp("iterator");
        self.push(IrOp::Move {
            dest: state,
            src: initial,
        });
        let header = self.new_block(Vec::new());
        let body_block = self.new_block(Vec::new());
        let exit = self.new_block(Vec::new());
        self.push(IrOp::Jump {
            block: header,
            args: Vec::new(),
        });
        self.current = header;
        self.push(IrOp::FuelCheck);
        let next = self.lower_call(
            &protocol.next,
            &[HirExpr {
                span: iterable.span.clone(),
                kind: HirExprKind::Local(state),
            }],
        )?;
        self.push(IrOp::MatchTag {
            scrutinee: next,
            tag: Name::new("Some"),
            owner: None,
            then_block: body_block,
            else_block: exit,
        });
        self.current = body_block;
        let element = self.temp("element");
        self.push(IrOp::Field {
            dest: element,
            base: next,
            name: Name::new("_0"),
        });
        let matched = self.new_block(Vec::new());
        self.test_pattern(element, pattern, matched, header);
        self.current = matched;
        let _ = self.expr(body);
        self.push(IrOp::Jump {
            block: header,
            args: Vec::new(),
        });
        self.current = exit;
        Some(())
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
            HirStmt::Assign { place, value } => {
                if let Some(value) = self.expr(value) {
                    self.store_place(place, value);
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
                pattern,
                iterable,
                iterator,
                body,
            } => {
                if let Some(iterator) = iterator {
                    let _ = self.lower_iterator_for(pattern, iterable, iterator, body);
                    return;
                }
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
                    target: HirCallTarget::Intrinsic("list_len".into()),
                    args: vec![iter],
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
                let element = self.temp("element");
                self.push(IrOp::Call {
                    dest: Some(element),
                    target: HirCallTarget::Intrinsic("list_get".into()),
                    args: vec![iter, index],
                });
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
                let matched = self.new_block(Vec::new());
                self.test_pattern(element, pattern, matched, header);
                self.current = matched;
                let _ = self.expr(body);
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

fn hir_place(expression: &HirExpr) -> Option<HirPlace> {
    match &expression.kind {
        HirExprKind::Local(local) => Some(HirPlace {
            local: *local,
            fields: Vec::new(),
        }),
        HirExprKind::Field { base, name } => {
            let mut place = hir_place(base)?;
            place.fields.push(*name);
            Some(place)
        }
        _ => None,
    }
}

fn classify_binary(hook: &str) -> Option<(IrBinaryOp, SmolStr)> {
    let (width, operation) = hook.split_once('.')?;
    let ty = match width {
        "int64" => SmolStr::new_static("Int"),
        "uint64" => SmolStr::new_static("UInt64"),
        "uint8" => SmolStr::new_static("UInt8"),
        "float64" => SmolStr::new_static("Float"),
        _ => return None,
    };
    let op = match operation {
        "add" => IrBinaryOp::Add,
        "subtract" => IrBinaryOp::Sub,
        "multiply" => IrBinaryOp::Mul,
        "divide" => IrBinaryOp::Div,
        "equals" => IrBinaryOp::Eq,
        "less_than" => IrBinaryOp::Lt,
        "wrapping_add" => IrBinaryOp::WrappingAdd,
        "wrapping_subtract" => IrBinaryOp::WrappingSub,
        "wrapping_multiply" => IrBinaryOp::WrappingMul,
        "checked_add" => IrBinaryOp::CheckedAdd,
        "checked_subtract" => IrBinaryOp::CheckedSub,
        "checked_multiply" => IrBinaryOp::CheckedMul,
        _ => return None,
    };
    Some((op, ty))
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
        IrOp::Call { dest, target, args } => {
            let dest = dest.map(|name| format!("{name} = ")).unwrap_or_default();
            let args: Vec<_> = args.iter().map(|name| name.as_str()).collect();
            let _ = writeln!(out, "  {dest}call {target}({})", args.join(", "));
        }
        IrOp::BeginCatch { handler } => {
            let _ = writeln!(out, "  begin_catch bb{handler}");
        }
        IrOp::MatchFailure => {
            let _ = writeln!(out, "  match_failure");
        }
        IrOp::EndCatch => {
            let _ = writeln!(out, "  end_catch");
        }
        IrOp::Assertion { site, arguments } => {
            let _ = writeln!(out, "  assert {:?} {arguments:?}", site.kind);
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
        IrOp::Closure {
            dest,
            symbol,
            captures,
        } => {
            let _ = writeln!(out, "  {dest} = closure {symbol} {captures:?}");
        }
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
        IrOp::Variant {
            dest, name, fields, ..
        } => {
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
        IrOp::Map { dest, entries } => {
            let _ = writeln!(out, "  {dest} = map {entries:?}");
        }
        IrOp::List { dest, items } => {
            let items: Vec<_> = items.iter().map(|n| n.as_str().to_owned()).collect();
            let _ = writeln!(out, "  {} = list [{}]", dest.as_str(), items.join(", "));
        }
        IrOp::StoreField {
            dest,
            base,
            name,
            value,
        } => {
            let _ = writeln!(out, "  {dest} = store_field {base}.{name}, {value}");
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
            ..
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
