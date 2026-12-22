//! Lower a checked body to owned [`nieve_ir::HirFunction`].

use std::ops::Range;

use nieve_base::Name;
use nieve_ir::hir::{
    HirCallTarget, HirExpr, HirExprKind, HirFunction, HirIterator, HirLiteral, HirMatchArm,
    HirParam, HirPattern, HirPatternField, HirPlace, HirStmt,
};
use smol_str::SmolStr;

use super::model::{BodyKey, DefKey, FunctionInfo, ItemKey, ItemKind, SemanticModel};
use super::{FunctionSignature, expression_span};
use crate::ast::{self, BindingKind, Expr, JumpKind, Statement};
use crate::eval::{self, Value};

type LoweringModels<'a> = (
    &'a SemanticModel,
    Option<(&'a [ast::Parameter], &'a SemanticModel)>,
);

/// Build HIR from a resolved body and its declaration metadata.
pub(crate) fn lower_function(
    symbol: Name,
    signature: &FunctionSignature,
    info: &FunctionInfo,
    block: &ast::Block,
    (model, defaults): LoweringModels<'_>,
    evaluate: &eval::Evaluate<'_>,
    resolve_target: &mut dyn FnMut(BodyKey) -> Option<HirCallTarget>,
) -> HirFunction {
    let mut context = Lowering {
        model,
        topic: None,
        parameters: &info.parameters,
        record_owner: info.owner.map(|owner| owner.name),
        evaluate,
        resolve_target,
    };
    let parameters = info
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| HirParam {
            name: parameter.binding.as_ref().map(|binding| binding.text),
            label: parameter.label,
            mutable: parameter.mutable,
            default: defaults.and_then(|(parameters, model)| {
                let expression = parameters.get(index)?.default.as_ref()?;
                Some(Box::new(lower_expr(
                    expression,
                    &mut Lowering {
                        model,
                        topic: None,
                        parameters: context.parameters,
                        record_owner: context.record_owner,
                        evaluate: context.evaluate,
                        resolve_target: context.resolve_target,
                    },
                )))
            }),
        })
        .collect();
    let body = lower_block(block, &mut context);
    HirFunction {
        name: Name::new(signature.name.as_deref().unwrap_or("_")),
        symbol,
        signature: signature.declared_type.clone(),
        parameters,
        body,
    }
}

struct Lowering<'a> {
    model: &'a SemanticModel,
    topic: Option<Name>,
    parameters: &'a [super::model::Parameter],
    record_owner: Option<Name>,
    evaluate: &'a eval::Evaluate<'a>,
    resolve_target: &'a mut dyn FnMut(BodyKey) -> Option<HirCallTarget>,
}

impl Lowering<'_> {
    fn local_name(&self, local: &super::model::Local) -> Name {
        let shadows_parameter = self.parameters.iter().any(|parameter| {
            parameter
                .binding
                .as_ref()
                .is_some_and(|binding| binding.text == local.name)
        });
        let overlaps_local = self.model.locals.iter().any(|other| {
            other.key != local.key
                && other.name == local.name
                && other.visible.start < local.visible.end
                && local.visible.start < other.visible.end
        });
        if shadows_parameter || overlaps_local {
            Name::new(&format!("{}%{}", local.name, local.declaration))
        } else {
            local.name
        }
    }

    fn reference_name(&self, name: Name, span: &Range<usize>) -> Name {
        self.model
            .references
            .iter()
            .find(|reference| reference.span == *span)
            .and_then(|reference| {
                self.model
                    .locals
                    .iter()
                    .find(|local| local.key == reference.target)
            })
            .map_or(name, |local| self.local_name(local))
    }

    fn binding_name(&self, name: &ast::Text) -> Name {
        self.model
            .locals
            .iter()
            .find(|local| {
                local.name == name.text
                    && self
                        .model
                        .declarations
                        .get(local.declaration)
                        .is_some_and(|declaration| declaration.span == name.span)
            })
            .map_or(name.text, |local| self.local_name(local))
    }
}

fn lower_block(block: &ast::Block, context: &mut Lowering<'_>) -> HirExpr {
    lower_block_structure(block, context).unwrap_or_else(|error| error)
}

fn lower_stmt(statement: &Statement, context: &mut Lowering<'_>) -> HirStmt {
    match lower_statement_structure(statement, 0..0, context) {
        Ok(Some(mut lowered)) => {
            match (statement, &mut lowered) {
                (Statement::Binding(binding), HirStmt::Bind { name, .. }) => {
                    if let Some(binding) = &binding.name {
                        *name = context.binding_name(binding);
                    }
                }
                (
                    Statement::Assignment {
                        target: Some(target),
                        ..
                    },
                    HirStmt::Assign { place, .. },
                ) => {
                    let mut target = target;
                    loop {
                        match target {
                            Expr::Name(name) => {
                                place.local = context.reference_name(name.text, &name.span);
                                break;
                            }
                            Expr::Field { base, .. } => target = base,
                            Expr::Borrow {
                                target: borrowed, ..
                            } => target = borrowed,
                            _ => break,
                        }
                    }
                }
                _ => {}
            }
            return lowered;
        }
        Err(error) => return HirStmt::Evaluate(error),
        Ok(None) => {}
    }
    match statement {
        Statement::While(loop_) if loop_.label.is_none() && loop_.pattern.is_none() => {
            match &loop_.condition {
                Some(condition) => HirStmt::While {
                    condition: lower_expr(condition, context),
                    body: lower_block(&loop_.body, context),
                },
                None => HirStmt::Unsupported(SmolStr::new_static("while without condition")),
            }
        }
        Statement::For(loop_) if loop_.label.is_none() => match (&loop_.pattern, &loop_.iterable) {
            (Some(pattern), Some(iterable)) => {
                let span = expression_span(iterable);
                let mut methods = context
                    .model
                    .effects
                    .iter()
                    .filter(|call| call.span == span && call.target.value_errors.is_some())
                    .map(|call| call.target.id)
                    .filter_map(|key| (context.resolve_target)(key))
                    .collect::<Vec<_>>();
                let iterator = match methods.pop() {
                    Some(HirCallTarget::Intrinsic(hook)) if hook == "collection.next" => None,
                    Some(next) => Some(HirIterator {
                        open: methods.pop(),
                        next,
                    }),
                    None => None,
                };
                HirStmt::For {
                    pattern: lower_pattern(pattern, context),
                    iterable: lower_expr(iterable, context),
                    iterator,
                    body: lower_block(&loop_.body, context),
                }
            }
            _ => HirStmt::Unsupported(SmolStr::new_static("for pattern")),
        },
        Statement::Binding(_) => HirStmt::Unsupported("destructuring binding".into()),
        Statement::Defer(_) => HirStmt::Unsupported("defer statement".into()),
        Statement::While(loop_) if loop_.label.is_some() => {
            HirStmt::Unsupported("labeled while loop".into())
        }
        Statement::While(_) => HirStmt::Unsupported("while pattern".into()),
        Statement::For(_) => HirStmt::Unsupported("labeled for loop".into()),
        Statement::Assignment { .. } => HirStmt::Unsupported("incomplete assignment".into()),
        Statement::Expression { .. } => HirStmt::Unsupported("missing statement expression".into()),
    }
}

pub(super) fn lower_place(expression: &Expr) -> Option<HirPlace> {
    match expression {
        Expr::Name(name) if !name.text.as_str().contains("::") => Some(HirPlace {
            local: name.text,
            fields: Vec::new(),
        }),
        Expr::Field { base, name, .. } => {
            let mut place = lower_place(base)?;
            place.fields.push(name.text);
            Some(place)
        }
        Expr::Borrow { target, .. } => lower_place(target),
        _ => None,
    }
}

fn resolved_variant(model: &SemanticModel, name: &ast::Text) -> Option<(Name, Name)> {
    model.references.iter().find_map(|reference| {
        if reference.span.end != name.span.end || reference.span.start < name.span.start {
            return None;
        }
        match reference.target {
            DefKey::Variant { name, owner } => Some((name, enum_owner(owner))),
            DefKey::Item(owner) if owner.kind == ItemKind::Enum => name
                .text
                .as_str()
                .rsplit_once("::")
                .map(|(_, name)| (Name::new(name), enum_owner(owner))),
            _ => None,
        }
    })
}

fn enum_owner(owner: ItemKey) -> Name {
    Name::new(&format!(
        "{}::{}#{}",
        owner.file.index(),
        owner.name,
        owner.ordinal
    ))
}

fn evaluated_literal(value: Value) -> Option<HirLiteral> {
    match value {
        Value::Integer {
            negative,
            magnitude,
        } => crate::eval::runtime_integer(negative, magnitude),
        Value::Unit => Some(HirLiteral::Unit),
        Value::Boolean(value) => Some(HirLiteral::Bool(value)),
        Value::Float(bits) => Some(HirLiteral::Float(f64::from_bits(bits).to_string().into())),
        Value::Char(value) => Some(HirLiteral::Char(value)),
        Value::Bytes(value) => Some(HirLiteral::Bytes(value)),
        Value::String(value) => Some(HirLiteral::String(value.into())),
        _ => None,
    }
}

fn evaluated_value(value: Value, span: &Range<usize>) -> Option<HirExprKind> {
    let materialize = |value| {
        Some(HirExpr {
            span: span.clone(),
            kind: evaluated_value(value, span)?,
        })
    };
    let variant = |owner: Option<ItemKey>, name, arguments: Vec<_>| {
        Some(HirExprKind::Variant {
            name,
            owner: owner.map(enum_owner),
            fields: arguments
                .into_iter()
                .map(|(label, value)| Some((label, materialize(value)?)))
                .collect::<Option<_>>()?,
        })
    };
    Some(match value {
        Value::Record { owner, fields } => HirExprKind::Record {
            type_name: Some(owner.name.as_str().into()),
            fields: fields
                .into_iter()
                .map(|(name, value)| Some((name, materialize(value)?)))
                .collect::<Option<_>>()?,
        },
        Value::List(values) => HirExprKind::List {
            items: values.into_iter().map(materialize).collect::<Option<_>>()?,
        },
        Value::Map(values) => HirExprKind::Map {
            entries: values
                .into_iter()
                .map(|(key, value)| Some((materialize(key)?, materialize(value)?)))
                .collect::<Option<_>>()?,
        },
        Value::Variant { name, arguments } => return variant(None, name, arguments),
        Value::TypedVariant {
            owner,
            name,
            arguments,
        } => return variant(Some(owner), name, arguments),
        scalar => HirExprKind::Literal(evaluated_literal(scalar)?),
    })
}

/// The shared structural part of checked HIR lowering. The context supplies phase-specific
/// operand resolution and diagnostics.
pub(super) trait StructuralLowering: Sized {
    type ExpressionExtension;
    type PatternExtension;
    type Error;

    fn expression(
        &mut self,
        expression: &Expr,
    ) -> Result<HirExpr<Self::ExpressionExtension, Self::PatternExtension>, Self::Error>;
    fn block(
        &mut self,
        block: &ast::Block,
    ) -> Result<HirExpr<Self::ExpressionExtension, Self::PatternExtension>, Self::Error>;
    fn statement(
        &mut self,
        statement: &Statement,
        block_span: Range<usize>,
    ) -> Result<HirStmt<Self::ExpressionExtension, Self::PatternExtension>, Self::Error>;
    fn pattern(
        &mut self,
        pattern: &ast::Pattern,
    ) -> Result<HirPattern<Self::PatternExtension>, Self::Error>;
    fn unsupported(&self, span: Range<usize>, reason: &'static str) -> Self::Error;
    fn static_invocation(
        &mut self,
        target: BodyKey,
        arguments: Vec<LoweredExpression<Self>>,
        span: Range<usize>,
    ) -> Result<LoweredExpression<Self>, Self::Error>;
    fn model(&self) -> &SemanticModel;
    fn topic(&self) -> Option<Name>;
    fn replace_topic(&mut self, topic: Option<Name>) -> Option<Name>;
}

type LoweredExpression<L> = HirExpr<
    <L as StructuralLowering>::ExpressionExtension,
    <L as StructuralLowering>::PatternExtension,
>;
type LoweredStatement<L> = HirStmt<
    <L as StructuralLowering>::ExpressionExtension,
    <L as StructuralLowering>::PatternExtension,
>;

pub(super) fn lower_structure<L: StructuralLowering>(
    expression: &Expr,
    context: &mut L,
) -> Result<Option<LoweredExpression<L>>, L::Error> {
    let span = expression_span(expression);
    let kind = match expression {
        Expr::PartialApply {
            callee: Some(callee),
            arguments,
            ..
        } => {
            return lower_application(callee, arguments, &span, true, context).map(Some);
        }
        Expr::Call {
            callee: Some(callee),
            arguments,
            ..
        } if context
            .model()
            .callable_applications
            .iter()
            .any(|application| application.span == span && application.target.is_none()) =>
        {
            return lower_application(callee, arguments, &span, false, context).map(Some);
        }
        Expr::Compose { left, stage, .. } => {
            return lower_composition(left, stage, &span, context).map(Some);
        }
        Expr::Dollar {
            kind: ast::DollarKind::Topic,
            ..
        } => {
            let name = context
                .topic()
                .ok_or_else(|| context.unsupported(span.clone(), "pipeline topic outside stage"))?;
            HirExprKind::Local(name)
        }
        Expr::Pipeline { left, stage, .. } => {
            let value = context.expression(left)?;
            let name = Name::new(&format!("%topic{}:{}", span.start, span.end));
            let previous = context.replace_topic(Some(name));
            let tail = if super::resolve::stage_uses_topic(stage) {
                context.expression(stage)
            } else {
                let topic = Expr::Dollar {
                    span: span.start..span.start,
                    kind: ast::DollarKind::Topic,
                };
                context.expression(&pipeline_call(&topic, stage, &span))
            };
            context.replace_topic(previous);
            HirExprKind::Block {
                statements: vec![HirStmt::Bind {
                    name,
                    mutable: false,
                    value,
                }],
                tail: Some(Box::new(tail?)),
            }
        }
        Expr::Jump {
            kind: JumpKind::Give,
            value,
            ..
        } => HirExprKind::Give {
            value: value
                .as_ref()
                .map(|value| context.expression(value).map(Box::new))
                .transpose()?,
        },
        Expr::Borrow { target, .. } => return context.expression(target).map(Some),
        Expr::Block(block) => return context.block(block).map(Some),
        Expr::If {
            condition,
            pattern: None,
            then_branch,
            else_branch,
            ..
        } => HirExprKind::If {
            condition: Box::new(context.expression(condition)?),
            then_branch: Box::new(context.block(then_branch)?),
            else_branch: else_branch
                .as_deref()
                .map(|block| context.block(block).map(Box::new))
                .transpose()?,
        },
        Expr::Match {
            scrutinee, arms, ..
        } => HirExprKind::Match {
            scrutinee: Box::new(context.expression(scrutinee)?),
            arms: arms
                .iter()
                .map(|arm| {
                    let pattern = arm.pattern.as_ref().ok_or_else(|| {
                        context.unsupported(arm.span.clone(), "empty match pattern")
                    })?;
                    let value = arm
                        .value
                        .as_ref()
                        .ok_or_else(|| context.unsupported(arm.span.clone(), "empty match arm"))?;
                    Ok(HirMatchArm {
                        pattern: context.pattern(pattern)?,
                        guard: arm
                            .guard
                            .as_ref()
                            .map(|guard| context.expression(guard))
                            .transpose()?,
                        body: context.expression(value)?,
                    })
                })
                .collect::<Result<_, _>>()?,
        },
        Expr::Field { base, name, .. }
            if context.model().references.iter().any(|reference| {
                reference.span == name.span && matches!(reference.target, DefKey::Function(_))
            }) =>
        {
            let target = context
                .model()
                .references
                .iter()
                .find_map(|reference| {
                    if reference.span == name.span
                        && let DefKey::Function(key) = reference.target
                    {
                        Some(BodyKey::Function(key))
                    } else {
                        None
                    }
                })
                .ok_or_else(|| context.unsupported(span.clone(), "unresolved method value"))?;
            let shape = context
                .model()
                .callable_values
                .iter()
                .rev()
                .find(|value| value.span == span)
                .cloned()
                .ok_or_else(|| {
                    context.unsupported(span.clone(), "unresolved method value signature")
                })?;
            if shape.mutable {
                return Err(
                    context.unsupported(span.clone(), "method value with writable parameters")
                );
            }
            let parameters: Vec<_> = (0..shape.labels.len())
                .map(|slot| adapter_local(&span, "parameter", slot))
                .collect();
            let value = context.expression(base)?;
            let body = context.static_invocation(
                target,
                parameters.iter().map(|&name| local(name, &span)).collect(),
                span.clone(),
            )?;
            HirExprKind::Block {
                statements: vec![HirStmt::Evaluate(value)],
                tail: Some(Box::new(HirExpr {
                    span: span.clone(),
                    kind: HirExprKind::Lambda {
                        parameters,
                        captures: Vec::new(),
                        body: Box::new(body),
                    },
                })),
            }
        }
        Expr::Field { base, name, .. } => HirExprKind::Field {
            base: Box::new(context.expression(base)?),
            name: name.text,
        },
        Expr::InterpolationText {
            literal,
            holes,
            index,
            ..
        } => {
            let text = super::literals::interpolation_parts(&literal.text, holes)
                .ok()
                .and_then(|parts| parts.get(*index).cloned())
                .ok_or_else(|| context.unsupported(span.clone(), "interpolation segment"))?;
            HirExprKind::Literal(HirLiteral::String(text.into()))
        }
        Expr::Collection {
            items,
            entries: true,
            target: None,
            ..
        } => HirExprKind::Map {
            entries: items
                .iter()
                .map(|item| {
                    let key = item.key.as_ref().ok_or_else(|| {
                        context.unsupported(span.clone(), "map entry without a key")
                    })?;
                    Ok((context.expression(key)?, context.expression(&item.value)?))
                })
                .collect::<Result<_, _>>()?,
        },
        Expr::Collection {
            items,
            entries: false,
            target: None,
            ..
        } => HirExprKind::List {
            items: items
                .iter()
                .map(|item| context.expression(&item.value))
                .collect::<Result<_, _>>()?,
        },
        _ => return Ok(None),
    };
    Ok(Some(HirExpr { span, kind }))
}

/// Synthetic locals cannot collide with written bindings. Each construction owns its namespace.
fn adapter_local(span: &Range<usize>, role: &str, index: usize) -> Name {
    Name::new(&format!(
        "%adapter{}:{}:{role}{index}",
        span.start, span.end
    ))
}

fn local<E, P>(name: Name, span: &Range<usize>) -> HirExpr<E, P> {
    HirExpr {
        span: span.clone(),
        kind: HirExprKind::Local(name),
    }
}

fn omitted<E, P>(span: &Range<usize>) -> HirExpr<E, P> {
    HirExpr {
        span: span.clone(),
        kind: HirExprKind::Literal(HirLiteral::Omitted),
    }
}

fn dynamic_call<E, P>(
    name: Name,
    arguments: Vec<HirExpr<E, P>>,
    span: &Range<usize>,
) -> HirExpr<E, P> {
    HirExpr {
        span: span.clone(),
        kind: HirExprKind::Call {
            target: HirCallTarget::Dynamic(name),
            arguments,
            effects: Vec::new(),
        },
    }
}

fn lower_application<L: StructuralLowering>(
    callee: &Expr,
    arguments: &[ast::Argument],
    span: &Range<usize>,
    partial: bool,
    context: &mut L,
) -> Result<LoweredExpression<L>, L::Error> {
    let application = context
        .model()
        .callable_applications
        .iter()
        .rev()
        .find(|application| application.span == *span)
        .cloned()
        .ok_or_else(|| context.unsupported(span.clone(), "unresolved callable application"))?;
    if application.mutable {
        return Err(context.unsupported(
            span.clone(),
            if partial {
                "partial application with writable parameters"
            } else {
                "dynamic call with writable parameters"
            },
        ));
    }
    let mut statements = Vec::new();
    let mut captures = Vec::new();
    let dynamic = if application.target.is_none() {
        let name = adapter_local(span, "callee", 0);
        statements.push(HirStmt::Bind {
            name,
            mutable: false,
            value: context.expression(callee)?,
        });
        captures.push(name);
        Some(name)
    } else {
        None
    };
    let receiver = if application.receiver {
        let Expr::Field { base, .. } = callee else {
            return Err(context.unsupported(span.clone(), "missing partial receiver"));
        };
        Some(base.as_ref())
    } else {
        None
    };
    if application.slots.len() != arguments.len() + usize::from(receiver.is_some()) {
        return Err(context.unsupported(span.clone(), "invalid callable application layout"));
    }
    let sources = receiver
        .into_iter()
        .map(Some)
        .chain(arguments.iter().map(|argument| argument.value.as_ref()));
    let mut slots: Vec<Option<LoweredExpression<L>>> =
        (0..application.parameter_count).map(|_| None).collect();
    for (source, slot) in sources.zip(application.slots) {
        let source = source
            .ok_or_else(|| context.unsupported(span.clone(), "missing application argument"))?;
        let destination = slots.get_mut(slot).ok_or_else(|| {
            context.unsupported(span.clone(), "invalid application argument slot")
        })?;
        if source.is_partial_hole() {
            continue;
        }
        if matches!(source, Expr::DefaultArgument(_)) {
            *destination = Some(omitted(span));
        } else {
            let name = adapter_local(span, "bound", slot);
            statements.push(HirStmt::Bind {
                name,
                mutable: false,
                value: context.expression(source)?,
            });
            captures.push(name);
            *destination = Some(local(name, span));
        }
    }
    let mut parameters = Vec::new();
    let arguments = slots
        .into_iter()
        .enumerate()
        .map(|(slot, value)| {
            value.unwrap_or_else(|| {
                if partial {
                    let name = adapter_local(span, "parameter", slot);
                    parameters.push(name);
                    local(name, span)
                } else {
                    omitted(span)
                }
            })
        })
        .collect();
    let call = if let Some(name) = dynamic {
        dynamic_call(name, arguments, span)
    } else if let Some(target) = application.target {
        context.static_invocation(target, arguments, span.clone())?
    } else {
        return Err(context.unsupported(span.clone(), "unresolved callable application"));
    };
    let tail = if partial {
        HirExpr {
            span: span.clone(),
            kind: HirExprKind::Lambda {
                parameters,
                body: Box::new(call),
                captures,
            },
        }
    } else {
        call
    };
    Ok(HirExpr {
        span: span.clone(),
        kind: HirExprKind::Block {
            statements,
            tail: Some(Box::new(tail)),
        },
    })
}

fn lower_composition<L: StructuralLowering>(
    left: &Expr,
    stage: &Expr,
    span: &Range<usize>,
    context: &mut L,
) -> Result<LoweredExpression<L>, L::Error> {
    let shape = |expression: &Expr| {
        let span = expression_span(expression);
        context
            .model()
            .callable_values
            .iter()
            .rev()
            .find(|value| value.span == span)
            .cloned()
    };
    let left_shape = shape(left)
        .ok_or_else(|| context.unsupported(span.clone(), "unresolved first composition stage"))?;
    let right_shape = shape(stage)
        .ok_or_else(|| context.unsupported(span.clone(), "unresolved later composition stage"))?;
    if left_shape.mutable || right_shape.mutable {
        return Err(context.unsupported(span.clone(), "composition with writable parameters"));
    }
    let first = adapter_local(span, "first", 0);
    let second = adapter_local(span, "second", 0);
    let parameters: Vec<_> = (0..left_shape.labels.len())
        .map(|slot| adapter_local(span, "parameter", slot))
        .collect();
    let first_call = dynamic_call(
        first,
        parameters.iter().map(|name| local(*name, span)).collect(),
        span,
    );
    let mut arguments = vec![first_call];
    arguments.extend((1..right_shape.labels.len()).map(|_| omitted(span)));
    Ok(HirExpr {
        span: span.clone(),
        kind: HirExprKind::Block {
            statements: vec![
                HirStmt::Bind {
                    name: first,
                    mutable: false,
                    value: context.expression(left)?,
                },
                HirStmt::Bind {
                    name: second,
                    mutable: false,
                    value: context.expression(stage)?,
                },
            ],
            tail: Some(Box::new(HirExpr {
                span: span.clone(),
                kind: HirExprKind::Lambda {
                    parameters,
                    body: Box::new(dynamic_call(second, arguments, span)),
                    captures: vec![first, second],
                },
            })),
        },
    })
}

pub(super) fn lower_block_structure<L: StructuralLowering>(
    block: &ast::Block,
    context: &mut L,
) -> Result<LoweredExpression<L>, L::Error> {
    let cutoff = context
        .model()
        .block_cutoffs
        .iter()
        .find(|cutoff| cutoff.block == block.span)
        .map(|cutoff| cutoff.reachable_statements);
    let statements = block
        .statements
        .iter()
        .take(cutoff.unwrap_or(block.statements.len()))
        .map(|statement| context.statement(statement, block.span.clone()))
        .collect::<Result<_, _>>()?;
    let tail = if cutoff.is_some() {
        None
    } else {
        block
            .tail
            .as_ref()
            .map(|expression| context.expression(expression).map(Box::new))
            .transpose()?
    };
    Ok(HirExpr {
        span: block.span.clone(),
        kind: HirExprKind::Block { statements, tail },
    })
}

pub(super) fn lower_statement_structure<L: StructuralLowering>(
    statement: &Statement,
    block_span: Range<usize>,
    context: &mut L,
) -> Result<Option<LoweredStatement<L>>, L::Error> {
    let lowered = match statement {
        Statement::Binding(binding) if binding.pattern.is_none() => {
            let name = binding
                .name
                .as_ref()
                .ok_or_else(|| context.unsupported(block_span.clone(), "incomplete binding"))?;
            let value = binding
                .value
                .as_ref()
                .ok_or_else(|| context.unsupported(block_span.clone(), "incomplete binding"))?;
            HirStmt::Bind {
                name: name.text,
                mutable: binding.kind == BindingKind::Var,
                value: context.expression(value)?,
            }
        }
        Statement::Assignment {
            target: Some(target),
            value: Some(value),
            ..
        } => {
            let place = lower_place(target)
                .ok_or_else(|| context.unsupported(block_span, "assignment target"))?;
            HirStmt::Assign {
                place,
                value: context.expression(value)?,
            }
        }
        Statement::Expression {
            value: Some(value), ..
        } => HirStmt::Evaluate(context.expression(value)?),
        _ => return Ok(None),
    };
    Ok(Some(lowered))
}

impl StructuralLowering for Lowering<'_> {
    type ExpressionExtension = std::convert::Infallible;
    type PatternExtension = std::convert::Infallible;
    type Error = HirExpr;

    fn expression(&mut self, expression: &Expr) -> Result<HirExpr, HirExpr> {
        Ok(lower_expr(expression, self))
    }

    fn block(&mut self, block: &ast::Block) -> Result<HirExpr, HirExpr> {
        Ok(lower_block(block, self))
    }

    fn statement(&mut self, statement: &Statement, _: Range<usize>) -> Result<HirStmt, HirExpr> {
        Ok(lower_stmt(statement, self))
    }

    fn pattern(&mut self, pattern: &ast::Pattern) -> Result<HirPattern, HirExpr> {
        Ok(lower_pattern(pattern, self))
    }

    fn static_invocation(
        &mut self,
        body: BodyKey,
        arguments: Vec<HirExpr>,
        span: Range<usize>,
    ) -> Result<HirExpr, HirExpr> {
        let target = (self.resolve_target)(body).ok_or_else(|| {
            self.unsupported(
                span.clone(),
                "callable adapter target has no executable body",
            )
        })?;
        Ok(HirExpr {
            span,
            kind: HirExprKind::Call {
                target,
                arguments,
                effects: Vec::new(),
            },
        })
    }

    fn model(&self) -> &SemanticModel {
        self.model
    }

    fn topic(&self) -> Option<Name> {
        self.topic
    }

    fn replace_topic(&mut self, topic: Option<Name>) -> Option<Name> {
        std::mem::replace(&mut self.topic, topic)
    }

    fn unsupported(&self, span: Range<usize>, reason: &'static str) -> HirExpr {
        HirExpr {
            span,
            kind: HirExprKind::Unsupported(reason.into()),
        }
    }
}

fn lower_expr(expression: &Expr, context: &mut Lowering<'_>) -> HirExpr {
    if let Expr::Block(block) = expression
        && context.model.lambda_bodies.contains(&block.span)
    {
        return HirExpr {
            span: block.span.clone(),
            kind: lower_lambda(&[], block, &block.span, context),
        };
    }
    match lower_structure(expression, context) {
        Ok(Some(expression)) | Err(expression) => return expression,
        Ok(None) => {}
    }
    let span = expression_span(expression);
    let kind = match expression {
        Expr::Unit(_) => HirExprKind::Literal(HirLiteral::Unit),
        Expr::Boolean(literal) => {
            HirExprKind::Literal(HirLiteral::Bool(literal.text.as_str() == "true"))
        }
        Expr::Integer(literal) => HirExprKind::Literal(HirLiteral::Int(literal.text.clone())),
        Expr::Float(literal) => HirExprKind::Literal(HirLiteral::Float(literal.text.clone())),
        Expr::Char(literal) | Expr::Byte(literal) | Expr::Bytes(literal) => {
            use super::literals::Decoded;
            match super::literals::decode(&literal.text) {
                Ok(Decoded::Char(value)) => HirExprKind::Literal(HirLiteral::Char(value)),
                Ok(Decoded::Byte(value)) => {
                    HirExprKind::Literal(HirLiteral::Int(value.to_string().into()))
                }
                Ok(Decoded::Bytes(value)) => HirExprKind::Literal(HirLiteral::Bytes(value)),
                _ => HirExprKind::Unsupported(SmolStr::new_static("malformed literal")),
            }
        }
        Expr::TypedLiteral { .. } | Expr::TypedText { .. } => context
            .model
            .literal_calls
            .get(&span)
            .and_then(|call| (context.evaluate)(call.expression(span.clone())).ok())
            .and_then(|value| evaluated_value(value, &span))
            .unwrap_or_else(|| HirExprKind::Unsupported("typed literal".into())),
        // Decode escapes, raw and multiline forms the same way the evaluator does; an interpolated
        // string has no single value and stays unsupported rather than printing its source.
        Expr::String(literal) => match super::literals::string_value(&literal.text) {
            Some(text) => HirExprKind::Literal(HirLiteral::String(text.into())),
            None => HirExprKind::Unsupported(SmolStr::new_static("interpolated string")),
        },
        Expr::Dollar {
            kind: ast::DollarKind::Implicit(index),
            ..
        } => HirExprKind::Local(context.reference_name(Name::new(&format!("${index}")), &span)),
        Expr::Name(name) => match resolved_variant(context.model, name) {
            Some((name, owner)) => {
                if let Some(shape) = context
                    .model
                    .callable_values
                    .iter()
                    .rev()
                    .find(|value| value.span == span)
                {
                    let parameters: Vec<_> = (0..shape.labels.len())
                        .map(|slot| adapter_local(&span, "parameter", slot))
                        .collect();
                    HirExprKind::Lambda {
                        body: Box::new(HirExpr {
                            span: span.clone(),
                            kind: HirExprKind::Variant {
                                name,
                                owner: Some(owner),
                                fields: shape
                                    .labels
                                    .iter()
                                    .copied()
                                    .zip(parameters.iter().map(|&name| local(name, &span)))
                                    .collect(),
                            },
                        }),
                        parameters,
                        captures: Vec::new(),
                    }
                } else {
                    HirExprKind::Variant {
                        name,
                        owner: Some(owner),
                        fields: Vec::new(),
                    }
                }
            }
            None => {
                let reference = context
                    .model
                    .references
                    .iter()
                    .find(|reference| reference.span == name.span)
                    .map(|reference| reference.target);
                if let Some(DefKey::Item(key)) = reference
                    && key.kind == ItemKind::Constant
                {
                    let constant = crate::eval::Expression {
                        span: span.clone(),
                        kind: crate::eval::Kind::Extension(crate::eval::CompilerKind::Local(
                            name.text, reference,
                        )),
                    };
                    let value = (context.evaluate)(constant)
                        .ok()
                        .and_then(|value| evaluated_value(value, &span));
                    return HirExpr {
                        span,
                        kind: value
                            .unwrap_or_else(|| HirExprKind::Unsupported("constant value".into())),
                    };
                }
                let function = match reference {
                    Some(DefKey::Function(key)) => Some(BodyKey::Function(key)),
                    _ => None,
                };
                match function.and_then(|key| (context.resolve_target)(key)) {
                    Some(HirCallTarget::Function {
                        symbol, mutable, ..
                    }) if mutable.is_empty() => HirExprKind::Literal(HirLiteral::Function(symbol)),
                    Some(target @ (HirCallTarget::Intrinsic(_) | HirCallTarget::Host(_))) => {
                        let shape = context
                            .model
                            .callable_values
                            .iter()
                            .rev()
                            .find(|value| value.span == span);
                        match shape {
                            Some(shape) if !shape.mutable => {
                                let parameters: Vec<_> = (0..shape.labels.len())
                                    .map(|slot| adapter_local(&span, "parameter", slot))
                                    .collect();
                                HirExprKind::Lambda {
                                    body: Box::new(HirExpr {
                                        span: span.clone(),
                                        kind: HirExprKind::Call {
                                            target,
                                            arguments: parameters
                                                .iter()
                                                .map(|&name| local(name, &span))
                                                .collect(),
                                            effects: Vec::new(),
                                        },
                                    }),
                                    parameters,
                                    captures: Vec::new(),
                                }
                            }
                            _ => HirExprKind::Unsupported(
                                "function value with an unsupported signature".into(),
                            ),
                        }
                    }
                    Some(_) => {
                        HirExprKind::Unsupported("function value with writable parameters".into())
                    }
                    None => HirExprKind::Local(context.reference_name(name.text, &name.span)),
                }
            }
        },
        Expr::If {
            condition,
            pattern: Some(pattern),
            then_branch,
            else_branch,
            ..
        } => HirExprKind::Match {
            scrutinee: Box::new(lower_expr(condition, context)),
            arms: vec![
                HirMatchArm {
                    pattern: lower_pattern(pattern, context),
                    guard: None,
                    body: lower_block(then_branch, context),
                },
                HirMatchArm {
                    pattern: HirPattern::Wildcard,
                    guard: None,
                    body: else_branch
                        .as_deref()
                        .map(|block| lower_block(block, context))
                        .unwrap_or_else(|| HirExpr {
                            span: span.clone(),
                            kind: HirExprKind::Literal(HirLiteral::Unit),
                        }),
                },
            ],
        },
        Expr::Jump {
            kind: JumpKind::Return,
            value,
            ..
        } => HirExprKind::Return {
            value: value
                .as_ref()
                .map(|value| Box::new(lower_expr(value, context))),
        },
        Expr::Lambda {
            parameters, body, ..
        } => lower_lambda(parameters, body, &span, context),
        Expr::Construct { arguments, .. } => HirExprKind::Record {
            type_name: context.record_owner.map(|name| name.as_str().into()),
            fields: lower_labeled_fields(arguments, context),
        },
        Expr::VariantShorthand {
            name, arguments, ..
        } => HirExprKind::Variant {
            name: name.text,
            owner: resolved_variant(context.model, name).map(|(_, owner)| owner),
            fields: arguments
                .as_ref()
                .map(|arguments| lower_optional_labeled_fields(arguments, context))
                .unwrap_or_default(),
        },
        Expr::Collection {
            entries: true,
            items,
            ..
        } => {
            let entries = items
                .iter()
                .map(|item| {
                    Some((
                        lower_expr(item.key.as_ref()?, context),
                        lower_expr(&item.value, context),
                    ))
                })
                .collect::<Option<_>>();
            entries.map_or_else(
                || HirExprKind::Unsupported("map entry without a key".into()),
                |entries| HirExprKind::Map { entries },
            )
        }
        Expr::Collection {
            entries: false,
            items,
            ..
        } => HirExprKind::List {
            items: items
                .iter()
                .filter(|item| item.key.is_none())
                .map(|item| lower_expr(&item.value, context))
                .collect(),
        },
        Expr::Call {
            callee: Some(callee),
            arguments,
            ..
        } => {
            if let Expr::Name(callee) = callee.as_ref()
                && let Some((name, owner)) = resolved_variant(context.model, callee)
            {
                return HirExpr {
                    span,
                    kind: HirExprKind::Variant {
                        name,
                        owner: Some(owner),
                        fields: lower_optional_labeled_fields(arguments, context),
                    },
                };
            }
            let (callee_span, callee_name, receiver) = match callee.as_ref() {
                Expr::Name(name) => (name.span.clone(), Some(name.text), None),
                Expr::Field { name, base, .. } => {
                    let receiver = context
                        .model
                        .calls
                        .iter()
                        .any(|call| call.span == name.span && call.implicit_receiver)
                        .then_some(base.as_ref());
                    (name.span.clone(), Some(name.text), receiver)
                }
                other => (expression_span(other), None, None),
            };
            if let Some(DefKey::Item(owner)) = context
                .model
                .references
                .iter()
                .find(|reference| reference.span == callee_span)
                .map(|reference| reference.target)
                && owner.kind == ItemKind::Struct
                && arguments
                    .iter()
                    .all(|argument| argument.label.is_some() && argument.value.is_some())
            {
                return HirExpr {
                    span,
                    kind: HirExprKind::Record {
                        type_name: Some(owner.name.as_str().into()),
                        fields: lower_labeled_fields(arguments, context),
                    },
                };
            }
            let (signature, effects) = call_info(context.model, &callee_span, callee_name);
            let resolved = context
                .model
                .calls
                .iter()
                .find(|call| call.span == callee_span && call.target.value_errors.is_none())
                .map(|call| call.target.id)
                .or_else(|| {
                    context
                        .model
                        .effects
                        .iter()
                        .chain(&context.model.in_place_effects)
                        .find(|call| call.span == span && call.target.value_errors.is_none())
                        .map(|call| call.target.id)
                })
                .or_else(|| {
                    context.model.references.iter().find_map(|reference| {
                        if reference.span == callee_span
                            && let DefKey::Function(key) = reference.target
                        {
                            Some(BodyKey::Function(key))
                        } else {
                            None
                        }
                    })
                });
            let mut dynamic_callee = None;
            let target = resolved
                .and_then(|target| (context.resolve_target)(target))
                .or_else(|| {
                    if context
                        .model
                        .effects
                        .iter()
                        .chain(&context.model.in_place_effects)
                        .any(|call| call.span == span && call.target.value_errors.is_some())
                        || matches!(callee.as_ref(), Expr::Lambda { .. })
                        || matches!(callee.as_ref(), Expr::Block(block)
                            if context.model.lambda_bodies.contains(&block.span))
                    {
                        let local = if let Expr::Name(name) = callee.as_ref() {
                            context.reference_name(name.text, &name.span)
                        } else {
                            let local = Name::new(&format!("%callee{}", span.start));
                            dynamic_callee = Some((local, lower_expr(callee, context)));
                            local
                        };
                        Some(HirCallTarget::Dynamic(local))
                    } else {
                        None
                    }
                })
                .unwrap_or(HirCallTarget::Unsupported(signature));
            if let HirCallTarget::Intrinsic(hook) = &target
                && matches!(
                    hook.as_str(),
                    "control.try" | "control.try_report" | "test.expect_throws"
                )
                && let [argument] = arguments.as_slice()
                && let Some(action) = &argument.value
            {
                let body = match action {
                    Expr::Lambda {
                        parameters, body, ..
                    } if parameters.is_empty() => lower_inline_lambda(body, context),
                    Expr::Block(block) => lower_inline_lambda(block, context),
                    Expr::Name(name) => match context
                        .model
                        .references
                        .iter()
                        .find(|reference| reference.span == name.span)
                        .map(|reference| reference.target)
                    {
                        Some(DefKey::Function(key)) => HirExpr {
                            span: name.span.clone(),
                            kind: HirExprKind::Call {
                                target: (context.resolve_target)(BodyKey::Function(key))
                                    .unwrap_or_else(|| {
                                        HirCallTarget::Unsupported(name.text.to_string())
                                    }),
                                arguments: Vec::new(),
                                effects: Vec::new(),
                            },
                        },
                        _ => lower_action_call(action, context),
                    },
                    _ => lower_action_call(action, context),
                };
                return HirExpr {
                    span,
                    kind: HirExprKind::Try {
                        body: Box::new(body),
                        expect_throw: hook == "test.expect_throws",
                        report: hook == "control.try_report",
                    },
                };
            }
            let source_args: Vec<_> = receiver
                .into_iter()
                .map(Some)
                .chain(arguments.iter().map(|argument| argument.value.as_ref()))
                .collect();
            let args = if let HirCallTarget::Function {
                parameter_count, ..
            } = &target
            {
                let slots = context
                    .model
                    .calls
                    .iter()
                    .find(|call| call.span == callee_span && call.slots.len() == source_args.len())
                    .map(|call| call.slots.clone())
                    .unwrap_or_else(|| (0..source_args.len()).collect());
                let mut args = vec![
                    HirExpr {
                        span: span.clone(),
                        kind: HirExprKind::Literal(HirLiteral::Omitted),
                    };
                    *parameter_count
                ];
                for (slot, source) in slots.into_iter().zip(source_args) {
                    let Some(destination) = args.get_mut(slot) else {
                        return HirExpr {
                            span,
                            kind: HirExprKind::Unsupported("invalid argument slot".into()),
                        };
                    };
                    if let Some(source) = source
                        && !matches!(source, Expr::DefaultArgument(_))
                    {
                        *destination = lower_expr(source, context);
                    }
                }
                args
            } else {
                source_args
                    .into_iter()
                    .flatten()
                    .filter(|source| !matches!(source, Expr::DefaultArgument(_)))
                    .map(|source| lower_expr(source, context))
                    .collect()
            };
            let call = HirExprKind::Call {
                target,
                arguments: args,
                effects,
            };
            if let Some((name, value)) = dynamic_callee {
                HirExprKind::Block {
                    statements: vec![HirStmt::Bind {
                        name,
                        mutable: false,
                        value,
                    }],
                    tail: Some(Box::new(HirExpr {
                        span: span.clone(),
                        kind: call,
                    })),
                }
            } else {
                call
            }
        }
        Expr::PartialApply { callee: None, .. } => {
            HirExprKind::Unsupported("partial application without callee".into())
        }
        Expr::Jump {
            kind: JumpKind::Break,
            ..
        } => HirExprKind::Unsupported("break jump".into()),
        Expr::Jump {
            kind: JumpKind::Continue,
            ..
        } => HirExprKind::Unsupported("continue jump".into()),
        Expr::Dollar {
            kind: ast::DollarKind::Hole,
            ..
        } => HirExprKind::Unsupported("partial application hole".into()),
        Expr::DefaultArgument(_) => HirExprKind::Unsupported("default argument expression".into()),
        Expr::Call { callee: None, .. } => HirExprKind::Unsupported("call without callee".into()),

        _ => HirExprKind::Unsupported(SmolStr::new_static("unlowered checked expression")),
    };
    HirExpr { span, kind }
}

fn lower_inline_lambda(block: &ast::Block, context: &mut Lowering<'_>) -> HirExpr {
    HirExpr {
        span: block.span.clone(),
        kind: HirExprKind::InlineLambda {
            body: Box::new(lower_block(block, context)),
        },
    }
}

fn lower_action_call(action: &Expr, context: &mut Lowering<'_>) -> HirExpr {
    let span = expression_span(action);
    let name = Name::new(&format!("%action{}", span.start));
    HirExpr {
        span: span.clone(),
        kind: HirExprKind::Block {
            statements: vec![HirStmt::Bind {
                name,
                mutable: false,
                value: lower_expr(action, context),
            }],
            tail: Some(Box::new(HirExpr {
                span,
                kind: HirExprKind::Call {
                    target: HirCallTarget::Dynamic(name),
                    arguments: Vec::new(),
                    effects: Vec::new(),
                },
            })),
        },
    }
}

/// Rewrite first-argument insertion using the checked stage's original call span.
fn pipeline_call(left: &Expr, stage: &Expr, pipeline_span: &Range<usize>) -> Expr {
    let inserted = ast::Argument {
        span: expression_span(left),
        label: None,
        value: Some(left.clone()),
    };
    match stage {
        Expr::Call {
            callee,
            arguments,
            type_arguments,
            span,
        } => {
            let mut arguments = arguments.clone();
            arguments.insert(0, inserted);
            Expr::Call {
                span: span.clone(),
                callee: callee.clone(),
                type_arguments: type_arguments.clone(),
                arguments,
            }
        }
        _ => Expr::Call {
            span: if matches!(stage, Expr::PartialApply { .. } | Expr::Compose { .. }) {
                pipeline_span.clone()
            } else {
                expression_span(stage)
            },
            callee: Some(Box::new(stage.clone())),
            type_arguments: None,
            arguments: vec![inserted],
        },
    }
}

fn lower_lambda(
    parameters: &[ast::Parameter],
    body: &ast::Block,
    span: &Range<usize>,
    context: &mut Lowering<'_>,
) -> HirExprKind {
    if context.model.crossed_lambdas.contains(&body.span.start) {
        return HirExprKind::Unsupported("jump across lambda boundary".into());
    }
    let referenced = |key| {
        context.model.references.iter().any(|reference| {
            reference.target == key
                && span.contains(&reference.span.start)
                && context.model.reference_is_reachable(reference.span.start)
        })
    };
    let mut captures = Vec::new();
    for local in &context.model.locals {
        if local.visible.start < span.start && referenced(local.key) {
            if local.kind == BindingKind::Var {
                return HirExprKind::Unsupported("mutable lambda capture".into());
            }
            let name = context.local_name(local);
            if !captures.contains(&name) {
                captures.push(name);
            }
        }
    }
    for parameter in context.parameters {
        if let (Some(key), Some(binding)) = (parameter.binding_id, &parameter.binding)
            && referenced(key)
        {
            if parameter.mutable {
                return HirExprKind::Unsupported("mutable lambda capture".into());
            }
            if !captures.contains(&binding.text) {
                captures.push(binding.text);
            }
        }
    }
    let parameters = if parameters.is_empty() {
        let implicit = context.model.locals.iter().filter(|local| {
            local.visible.start == body.span.start && local.name.as_str().starts_with('$')
        });
        if implicit.clone().any(|local| local.kind == BindingKind::Var) {
            return HirExprKind::Unsupported("mutable lambda parameter".into());
        }
        implicit.map(|local| context.local_name(local)).collect()
    } else {
        if parameters.iter().any(|parameter| parameter.mutable) {
            return HirExprKind::Unsupported("mutable lambda parameter".into());
        }
        parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                parameter.binding.as_ref().map_or_else(
                    || Name::new(&format!("%unused{index}")),
                    |name| context.binding_name(name),
                )
            })
            .collect()
    };
    let body = lower_block(body, context);
    HirExprKind::Lambda {
        parameters,
        body: Box::new(body),
        captures,
    }
}

fn lower_pattern(pattern: &ast::Pattern, context: &Lowering<'_>) -> HirPattern {
    let model = context.model;
    let matched = match &pattern.kind {
        ast::PatternKind::Wildcard => HirPattern::Wildcard,
        ast::PatternKind::Bind(name) => HirPattern::Bind(context.binding_name(name)),
        ast::PatternKind::Unit => HirPattern::Literal(HirLiteral::Unit),
        ast::PatternKind::Boolean(value) => HirPattern::Literal(HirLiteral::Bool(*value)),
        ast::PatternKind::Integer(literal) => {
            HirPattern::Literal(HirLiteral::Int(literal.text.clone()))
        }
        ast::PatternKind::String(literal) => match super::literals::string_value(&literal.text) {
            Some(text) => HirPattern::Literal(HirLiteral::String(text.into())),
            None => HirPattern::Unsupported(SmolStr::new_static("interpolated string pattern")),
        },
        ast::PatternKind::Constructor {
            name,
            arguments,
            rest,
            ..
        } => HirPattern::Variant {
            owner: resolved_variant(model, name).map(|(_, owner)| owner),
            name: Name::new(
                name.text
                    .as_str()
                    .rsplit("::")
                    .next()
                    .unwrap_or(name.text.as_str()),
            ),
            fields: arguments
                .as_ref()
                .map(|arguments| {
                    arguments
                        .iter()
                        .map(|argument| HirPatternField {
                            label: argument.label.as_ref().map(|label| label.text),
                            pattern: argument
                                .pattern
                                .as_ref()
                                .map(|pattern| lower_pattern(pattern, context))
                                .unwrap_or(HirPattern::Wildcard),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            rest: *rest,
        },
        ast::PatternKind::Path(name) => HirPattern::Variant {
            owner: resolved_variant(model, name).map(|(_, owner)| owner),
            name: Name::new(
                name.text
                    .as_str()
                    .rsplit("::")
                    .next()
                    .unwrap_or(name.text.as_str()),
            ),
            fields: Vec::new(),
            rest: false,
        },
    };
    match &pattern.alias {
        Some(alias) => HirPattern::Alias(context.binding_name(alias), Box::new(matched)),
        None => matched,
    }
}

fn lower_labeled_fields(
    arguments: &[ast::Argument],
    context: &mut Lowering<'_>,
) -> Vec<(Name, HirExpr)> {
    arguments
        .iter()
        .filter_map(|argument| {
            let label = argument.label.as_ref()?.text;
            let value = argument.value.as_ref()?;
            Some((label, lower_expr(value, context)))
        })
        .collect()
}

fn lower_optional_labeled_fields(
    arguments: &[ast::Argument],
    context: &mut Lowering<'_>,
) -> Vec<(Option<Name>, HirExpr)> {
    arguments
        .iter()
        .filter_map(|argument| {
            let value = argument.value.as_ref()?;
            Some((
                argument.label.as_ref().map(|label| label.text),
                lower_expr(value, context),
            ))
        })
        .collect()
}

fn call_info(
    model: &SemanticModel,
    callee_span: &Range<usize>,
    callee_name: Option<Name>,
) -> (String, Vec<String>) {
    // Prefer `ResolvedCall` when present (generics, defaults, constructors…).
    // Ordinary same-file calls often omit that table; fall back to the reference
    // signature, then to the callee's written name (still a resolved identity in
    // the checker, just not mirrored into `calls`).
    let signature = model
        .calls
        .iter()
        .find(|call| &call.span == callee_span)
        .map(|call| call.signature.clone())
        .or_else(|| {
            model.references.iter().find_map(|reference| {
                (&reference.span == callee_span).then(|| {
                    model
                        .symbol_for(reference.target, reference.kind)
                        .map(|symbol| symbol.signature.into_owned())
                })?
            })
        })
        .or_else(|| callee_name.map(|name| format!("fn {}", name.as_str())));
    let Some(signature) = signature else {
        return ("<unresolved>".into(), Vec::new());
    };
    let mut effects = Vec::new();
    if signature.contains("suspend") {
        effects.push("suspend".into());
    }
    if let Some(index) = signature.find("throws ") {
        let rest = &signature[index..];
        let end = rest.find([' ', ',', ')']).unwrap_or(rest.len());
        effects.push(rest[..end].to_owned());
    }
    (signature, effects)
}
