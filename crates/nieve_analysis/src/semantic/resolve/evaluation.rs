//! Lower an already-resolved expression into the compile-time evaluator's instruction set.

use std::cell::Cell;

use crate::eval::{self, Arm, Error, ErrorKind, Expression, Kind, Statement, Value};

use super::*;

pub(super) fn constant_expression(
    value: &Expr,
    expected: Option<&Type>,
    body: Body<'_>,
    scope: Scope<'_>,
    core: &Arc<CoreTypes>,
) -> Result<Value, Diagnostic> {
    let mut model = empty_model(core);
    let resolved = model.resolve_expected(value, expected, body, scope);
    if let Some(error) = model.diagnostics.into_iter().next() {
        return Err(error);
    }
    if resolved.is_none() {
        return Err(diagnostic(Error {
            kind: ErrorKind::Unsupported,
            span: expression_span(value),
        }));
    }
    let mut calls = HashMap::new();
    for call in &model.effects {
        calls.entry(call.span.clone()).or_insert(call);
    }
    let mut enumerations = HashMap::new();
    let mut variants = HashMap::new();
    for reference in &model.references {
        match reference.target {
            DefKey::Item(item) if item.kind == ItemKind::Enum => {
                enumerations.insert(reference.span.clone(), item);
            }
            DefKey::Variant { owner, name } => {
                variants.insert(reference.span.end, (reference.span.start, owner, name));
            }
            _ => {}
        }
    }
    let lowering = Lowering {
        resolver: scope.resolver,
        calls,
        enumerations,
        variants,
        remaining: Cell::new(eval::FUEL_LIMIT),
    };
    lowering
        .expression(value, 0)
        .and_then(|expression| scope.resolver.evaluate_const(expression))
        .map_err(diagnostic)
}

fn diagnostic(Error { kind, span }: Error) -> Diagnostic {
    let (code, message) = match kind {
        ErrorKind::Unsupported => (
            "nv::annotation::non_constant_argument",
            "attribute arguments must be compile-time constants".to_owned(),
        ),
        ErrorKind::FuelLimit => (
            "nv::eval::limit",
            "compile-time expression exhausted its execution budget".into(),
        ),
        ErrorKind::DepthLimit => (
            "nv::eval::limit",
            "compile-time expression exceeded its nesting limit".into(),
        ),
        ErrorKind::ValueLimit => (
            "nv::eval::limit",
            "compile-time expression exceeded its value size limit".into(),
        ),
        ErrorKind::Overflow => (
            "nv::eval::arithmetic",
            "integer overflow during compile-time evaluation".into(),
        ),
        ErrorKind::DivideByZero => (
            "nv::eval::arithmetic",
            "division by zero during compile-time evaluation".into(),
        ),
        ErrorKind::Thrown(message) => (
            "nv::eval::thrown",
            message.map_or_else(
                || "compile-time expression threw".into(),
                |message| format!("compile-time expression threw: {message}"),
            ),
        ),
    };
    Diagnostic {
        code,
        message,
        span,
    }
}

struct Lowering<'a> {
    resolver: &'a dyn Resolver,
    calls: HashMap<Range<usize>, &'a super::super::effects::Effect>,
    enumerations: HashMap<Range<usize>, ItemKey>,
    variants: HashMap<usize, (usize, ItemKey, Name)>,
    remaining: Cell<u32>,
}

impl Lowering<'_> {
    fn consume(&self, span: &Range<usize>) -> Result<(), Error> {
        let remaining = self.remaining.get().checked_sub(1).ok_or_else(|| Error {
            kind: ErrorKind::FuelLimit,
            span: span.clone(),
        })?;
        self.remaining.set(remaining);
        Ok(())
    }

    fn expression(&self, term: &Expr, depth: u16) -> Result<Expression, Error> {
        let span = expression_span(term);
        self.consume(&span)?;
        let unsupported = || Error {
            kind: ErrorKind::Unsupported,
            span: span.clone(),
        };
        if depth >= eval::DEPTH_LIMIT {
            return Err(Error {
                kind: ErrorKind::DepthLimit,
                span,
            });
        }
        let next = depth + 1;
        let lower = |expression| self.expression(expression, next);
        let kind = match term {
            Expr::Name(name) => {
                if let Some((owner, variant)) = self.enum_value(name) {
                    Kind::Variant(owner, variant, Vec::new())
                } else {
                    Kind::Local(
                        name.text,
                        self.resolver.public_constant_reference(name.text),
                    )
                }
            }
            Expr::Block(block) => return self.block(block, next),
            Expr::If {
                condition,
                pattern: None,
                then_branch,
                else_branch,
                ..
            } => Kind::If {
                condition: Box::new(lower(condition)?),
                yes: Box::new(self.block(then_branch, next)?),
                no: else_branch
                    .as_deref()
                    .map(|block| self.block(block, next).map(Box::new))
                    .transpose()?,
            },
            Expr::Match {
                scrutinee, arms, ..
            } => Kind::Match(
                Box::new(lower(scrutinee)?),
                arms.iter()
                    .map(|arm| {
                        Ok(Arm {
                            pattern: self
                                .pattern(arm.pattern.as_ref().ok_or_else(unsupported)?, next)?,
                            guard: arm.guard.as_ref().map(lower).transpose()?,
                            value: lower(arm.value.as_ref().ok_or_else(unsupported)?)?,
                        })
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Call {
                callee: Some(callee),
                arguments,
                ..
            } => {
                if let Expr::Name(name) = callee.as_ref()
                    && let Some((owner, variant)) = self.enum_value(name)
                {
                    let fields = self.arguments(arguments, next, &span)?;
                    return Ok(Expression {
                        span,
                        kind: Kind::Variant(owner, variant, fields),
                    });
                }
                let target = self
                    .calls
                    .get(&span)
                    .filter(|call| call.target.value_errors.is_none())
                    .ok_or_else(unsupported)?;
                let function = self.resolver.function(target.target.id);
                if let DefKey::Item(owner) = function.definition
                    && owner.kind == ItemKind::Struct
                    && function.parameters.len() == arguments.len()
                {
                    let fields = self
                        .arguments(arguments, next, &span)?
                        .into_iter()
                        .map(|(label, term)| Ok((label.ok_or_else(unsupported)?, term)))
                        .collect::<Result<_, _>>()?;
                    Kind::Record(owner, fields)
                } else {
                    let intrinsic = function.const_intrinsic.ok_or_else(unsupported)?;
                    if function.effect_clause.as_ref().is_some_and(|effects| {
                        effects.may_suspend() || !effects.projections.is_empty()
                    }) {
                        return Err(unsupported());
                    }
                    let receiver = if function.parameters.len() == arguments.len() + 1
                        && let Expr::Field { base, .. } = callee.as_ref()
                    {
                        Some(base.as_ref())
                    } else {
                        None
                    };
                    let arguments = receiver
                        .into_iter()
                        .map(lower)
                        .chain(arguments.iter().map(|argument| {
                            lower(argument.value.as_ref().ok_or_else(unsupported)?)
                        }))
                        .collect::<Result<_, _>>()?;
                    Kind::Invoke(intrinsic, arguments)
                }
            }
            Expr::Field { base, name, .. } => Kind::Field(Box::new(lower(base)?), name.text),
            Expr::Collection {
                items,
                entries: true,
                target: None,
                ..
            } => Kind::Map(
                items
                    .iter()
                    .map(|item| {
                        let key = item.key.as_ref().ok_or_else(unsupported)?;
                        Ok((lower(key)?, lower(&item.value)?))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Collection {
                items,
                entries: false,
                target: None,
                ..
            } => Kind::List(
                items
                    .iter()
                    .map(|item| lower(&item.value))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::VariantShorthand {
                name, arguments, ..
            } => {
                let (owner, variant) = self.enum_value(name).ok_or_else(unsupported)?;
                Kind::Variant(
                    owner,
                    variant,
                    self.arguments(arguments.as_deref().unwrap_or_default(), next, &span)?,
                )
            }
            Expr::NumericLiteral {
                value, fractional, ..
            } => {
                let term = if *fractional {
                    Expr::Float(value.clone())
                } else {
                    Expr::Integer(value.clone())
                };
                Kind::Value(Value::read(&term, &|_| None).map_err(|_| unsupported())?)
            }
            Expr::Integer(_)
            | Expr::Float(_)
            | Expr::String(_)
            | Expr::Markdown(_)
            | Expr::Boolean(_)
            | Expr::Unit(_) => {
                Kind::Value(Value::read(term, &|_| None).map_err(|_| unsupported())?)
            }
            _ => return Err(unsupported()),
        };
        Ok(Expression { span, kind })
    }

    fn enum_value(&self, value: &Text) -> Option<(ItemKey, Name)> {
        let &owner = self.enumerations.get(&value.span)?;
        let name = value.text.as_str().rsplit("::").next()?;
        Some((owner, Name::new(name)))
    }

    fn arguments(
        &self,
        arguments: &[Argument],
        depth: u16,
        span: &Range<usize>,
    ) -> Result<Vec<(Option<Name>, Expression)>, Error> {
        arguments
            .iter()
            .map(|argument| {
                let value = argument.value.as_ref().ok_or_else(|| Error {
                    kind: ErrorKind::Unsupported,
                    span: span.clone(),
                })?;
                Ok((
                    argument.label.as_ref().map(|label| label.text),
                    self.expression(value, depth)?,
                ))
            })
            .collect()
    }

    fn block(&self, block: &Block, depth: u16) -> Result<Expression, Error> {
        let unsupported = || Error {
            kind: ErrorKind::Unsupported,
            span: block.span.clone(),
        };
        let lower = |expression| self.expression(expression, depth);
        let statements = block
            .statements
            .iter()
            .map(|statement| {
                Ok(match statement {
                    ast::Statement::Binding(binding) if binding.pattern.is_none() => {
                        let name = binding.name.as_ref().ok_or_else(unsupported)?;
                        let value = binding.value.as_ref().ok_or_else(unsupported)?;
                        Statement::Bind(name.text, lower(value)?)
                    }
                    ast::Statement::Assignment {
                        target: Some(Expr::Name(name)),
                        value: Some(value),
                        ..
                    } => Statement::Assign(name.text, lower(value)?),
                    ast::Statement::Expression {
                        value: Some(value), ..
                    } => Statement::Evaluate(lower(value)?),
                    ast::Statement::For(loop_) if loop_.label.is_none() => {
                        let Some(ast::Pattern {
                            kind: ast::PatternKind::Bind(name),
                            alias: None,
                            ..
                        }) = &loop_.pattern
                        else {
                            return Err(unsupported());
                        };
                        let iterable = loop_.iterable.as_ref().ok_or_else(unsupported)?;
                        Statement::For(
                            name.text,
                            lower(iterable)?,
                            self.block(&loop_.body, depth + 1)?,
                        )
                    }
                    _ => return Err(unsupported()),
                })
            })
            .collect::<Result<_, _>>()?;
        let tail = block
            .tail
            .as_ref()
            .map(|expression| lower(expression).map(Box::new))
            .transpose()?;
        Ok(Expression {
            span: block.span.clone(),
            kind: Kind::Block(statements, tail),
        })
    }

    fn pattern(&self, value: &ast::Pattern, depth: u16) -> Result<eval::Pattern, Error> {
        self.consume(&value.span)?;
        use ast::PatternKind;
        use eval::Pattern;
        let error = |kind| Error {
            kind,
            span: value.span.clone(),
        };
        if depth >= eval::DEPTH_LIMIT {
            return Err(error(ErrorKind::DepthLimit));
        }
        let lowered = match &value.kind {
            PatternKind::Wildcard => Pattern::Wildcard,
            PatternKind::Bind(name) => Pattern::Binding(name.text),
            PatternKind::Boolean(value) => Pattern::Literal(Value::Boolean(*value)),
            PatternKind::Unit => Pattern::Literal(Value::Unit),
            PatternKind::Integer(literal) | PatternKind::String(literal) => {
                let term = if matches!(&value.kind, PatternKind::Integer(_)) {
                    Expr::Integer(literal.clone())
                } else {
                    Expr::String(literal.clone())
                };
                Pattern::Literal(
                    Value::read(&term, &|_| None).map_err(|_| error(ErrorKind::Unsupported))?,
                )
            }
            PatternKind::Constructor {
                name,
                arguments,
                rest,
                ..
            } => {
                let &(_, owner, name) = self
                    .variants
                    .get(&name.span.end)
                    .filter(|(start, _, _)| *start >= name.span.start)
                    .ok_or_else(|| error(ErrorKind::Unsupported))?;
                Pattern::Variant {
                    owner,
                    name,
                    rest: *rest,
                    fields: arguments
                        .iter()
                        .flatten()
                        .map(|argument| {
                            let subpattern = argument
                                .pattern
                                .as_ref()
                                .ok_or_else(|| error(ErrorKind::Unsupported))?;
                            Ok((
                                argument.label.as_ref().map(|label| label.text),
                                self.pattern(subpattern, depth + 1)?,
                            ))
                        })
                        .collect::<Result<_, _>>()?,
                }
            }
            _ => return Err(error(ErrorKind::Unsupported)),
        };
        Ok(match &value.alias {
            Some(alias) => Pattern::Alias(alias.text, Box::new(lowered)),
            None => lowered,
        })
    }
}
