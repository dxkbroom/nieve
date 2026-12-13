//! Evaluate checked compile-time expressions without a session, host, or runtime environment.

pub(crate) mod format;
mod intrinsic;
pub(crate) mod text_intrinsics;

use std::{ops::Range, sync::Arc};

use crate::Code;
use nieve_base::Name;

pub(crate) use crate::semantic::constant::ConstValue as Value;
pub(crate) use intrinsic::Intrinsic;

/// A plain string literal whose decoded text is `text`, for checks that take a `TextLiteral`.
pub(crate) fn quote_text(text: &str) -> String {
    format::quote_string(text)
}

pub(crate) fn check_default_number(
    primitive: crate::semantic::Primitive,
    source: &str,
) -> Option<bool> {
    match primitive {
        crate::semantic::Primitive::Int64 => Some(
            crate::semantic::literals::integer_token(source)
                .and_then(|(negative, magnitude)| intrinsic::signed_int64(negative, magnitude))
                .is_some(),
        ),
        crate::semantic::Primitive::Float64 => Some(intrinsic::float_value(source, false).is_ok()),
        _ => None,
    }
}

pub(crate) const FUEL_LIMIT: u32 = 10_000;
pub(crate) const DEPTH_LIMIT: u16 = 128;
pub(crate) const REFLECTION_CYCLE_DIAGNOSTIC: Code = Code::ReflectionCycle;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Expression {
    pub(crate) span: Range<usize>,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Value(Value),
    Local(Name, Option<crate::semantic::DefKey>),
    Block(Vec<Statement>, Option<Box<Expression>>),
    If {
        condition: Box<Expression>,
        yes: Box<Expression>,
        no: Option<Box<Expression>>,
    },
    Match(Box<Expression>, Vec<Arm>),
    Invoke(Intrinsic, Vec<Expression>),
    Reflect {
        request: Reflection,
        ty: crate::semantic::Type,
        item: Option<Box<Expression>>,
        from: usize,
    },
    Literal(crate::semantic::BodyKey, Value),
    Attribute(crate::semantic::ItemKey, Vec<Option<Value>>),
    Call {
        target: crate::semantic::BodyKey,
        parameter_count: usize,
        arguments: Vec<(usize, Expression)>,
    },
    List(Vec<Expression>),
    Map(Vec<(Expression, Expression)>),
    Variant(
        crate::semantic::ItemKey,
        Name,
        Vec<(Option<Name>, Expression)>,
    ),
    Record(crate::semantic::ItemKey, Vec<(Name, Expression)>),
    Field(Box<Expression>, Name),
    /// A call the host implements: a bodyless function declared in a host package. Only
    /// runtime programs contain it; compile-time evaluation has no host.
    Host(crate::semantic::BodyKey, Vec<Expression>),
    /// A call of a compile-time callable whose `var` parameters are written back to the caller's
    /// places when it returns. `call` is a `Kind::Call`.
    WriteBack {
        call: Box<Expression>,
        writes: Vec<(usize, Place)>,
    },
    /// Evaluates the expression and stores it in the place; the result is `()`. A mutating
    /// intrinsic such as `StringBuilder.append` returns its new receiver this way.
    Mutate(Place, Box<Expression>),
}

/// A local, or a field path inside one, that a `var` argument names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    pub(crate) name: Name,
    pub(crate) fields: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Arm {
    pub(crate) pattern: Pattern,
    pub(crate) guard: Option<Expression>,
    pub(crate) value: Expression,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pattern {
    Wildcard,
    Binding(Name),
    Alias(Name, Box<Pattern>),
    Literal(Value),
    Variant {
        owner: crate::semantic::ItemKey,
        name: Name,
        fields: Vec<(Option<Name>, Pattern)>,
        rest: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Statement {
    Bind(Name, Expression),
    Assign(Name, Expression),
    Evaluate(Expression),
    For(Name, Expression, Expression),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Error {
    pub(crate) kind: ErrorKind,
    pub(crate) span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    Unsupported,
    FuelLimit,
    DepthLimit,
    ValueLimit,
    Overflow,
    DivideByZero,
    MalformedText,
    NonDecimal,
    InvalidLiteral,
    InvalidAttribute,
    InvalidCallable,
    MissingResource(String),
    InvalidReflection,
    ReflectionCycle,
    Thrown {
        message: Option<String>,
        value: Box<Value>,
    },
    /// The host refused or failed a call.
    Host(String),
    /// A thrown record with `message`, `start` and `length` fields, such as `SegmentError`:
    /// the message and a range of decoded characters.
    ThrownRange(String, usize, usize),
    /// A hard assertion failure (`assert`, `fail`, or `expect_throws` without a throw). Soft
    /// `check` failures are collected on the evaluator instead. Boxed so `Error` stays small.
    Assertion(Box<AssertionFailure>),
}

/// Details of an assertion failure shared by hard `ErrorKind::Assertion` and soft `SoftFailure`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AssertionFailure {
    pub(crate) message: Option<String>,
    /// Span of the condition expression, when the failure came from `assert`/`check`.
    pub(crate) condition: Option<Range<usize>>,
    /// `actual` operand for equality assertions: item-relative span and `Debug` text.
    pub(crate) left: Option<(Range<usize>, String)>,
    /// `expected` operand for equality assertions: item-relative span and `Debug` text.
    pub(crate) right: Option<(Range<usize>, String)>,
    /// Equality diff or call-operand `Debug` lines for reporters.
    pub(crate) detail: Option<String>,
}

/// A soft `check` failure recorded while a body kept running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SoftFailure {
    pub(crate) failure: AssertionFailure,
    pub(crate) span: Range<usize>,
}

pub(crate) type Evaluate<'a> = dyn Fn(Expression) -> Result<Value, Error> + 'a;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Reflection {
    Fields,
    Variants,
    Attributes,
    ItemsWith,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) body: Expression,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Parameter {
    pub(crate) name: Option<Name>,
    pub(crate) default: Option<Expression>,
}

#[derive(Clone, Copy)]
pub(crate) enum ProgramKey {
    Literal(crate::semantic::BodyKey),
    Attribute(crate::semantic::ItemKey),
    Constant(crate::semantic::ItemKey),
    Callable(crate::semantic::BodyKey),
}

pub(crate) fn evaluate(expression: &Expression) -> Result<Value, Error> {
    evaluate_with_programs(
        expression,
        &|_| Err(ErrorKind::Unsupported),
        &|_| None,
        &|_, _, _, _| Err(ErrorKind::InvalidReflection),
    )
}

pub(crate) type ReadResource<'a> = dyn Fn(&str) -> Option<Arc<str>> + 'a;
pub(crate) type InspectType<'a> = dyn Fn(Reflection, &crate::semantic::Type, Option<&Value>, usize) -> Result<Arc<Value>, ErrorKind>
    + 'a;

pub(crate) type HostCall<'a> =
    dyn Fn(crate::semantic::BodyKey, Vec<Value>) -> Result<Value, ErrorKind> + 'a;

/// The execution budget: steps charged per expression and per copied value, and the nesting
/// depth of expressions and calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) fuel: u32,
    pub(crate) depth: u16,
}

impl Limits {
    pub(crate) const COMPILE_TIME: Self = Self {
        fuel: FUEL_LIMIT,
        depth: DEPTH_LIMIT,
    };
}

pub(crate) fn evaluate_with_programs(
    expression: &Expression,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    resource: &ReadResource<'_>,
    inspect_type: &InspectType<'_>,
) -> Result<Value, Error> {
    evaluate_with_host(
        expression,
        Limits::COMPILE_TIME,
        program,
        resource,
        inspect_type,
        &|_, _| Err(ErrorKind::Unsupported),
    )
    .map(|(value, soft)| {
        debug_assert!(soft.is_empty());
        value
    })
}

/// Evaluate with a host that implements bodyless host functions. The runtime interpreter
/// behind `nieve run` uses this with larger limits. Soft `check` failures are returned alongside
/// a successful value; callers that ignore them should treat a non-empty list as a failure.
pub(crate) fn evaluate_with_host(
    expression: &Expression,
    limits: Limits,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    resource: &ReadResource<'_>,
    inspect_type: &InspectType<'_>,
    host: &HostCall<'_>,
) -> Result<(Value, Vec<SoftFailure>), Error> {
    let mut evaluator = Evaluator {
        fuel: limits.fuel,
        depth_limit: limits.depth,
        locals: Vec::new(),
        soft_failures: Vec::new(),
        program,
        resource,
        inspect_type,
        host,
    };
    let value = evaluator.expression(expression, 0)?;
    Ok((value, evaluator.soft_failures))
}

struct Evaluator<'a> {
    fuel: u32,
    depth_limit: u16,
    locals: Vec<(Name, Value)>,
    soft_failures: Vec<SoftFailure>,
    program: &'a dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    resource: &'a ReadResource<'a>,
    inspect_type: &'a InspectType<'a>,
    host: &'a HostCall<'a>,
}

impl Evaluator<'_> {
    fn tick(&mut self, span: &Range<usize>) -> Result<(), Error> {
        self.fuel = self.fuel.checked_sub(1).ok_or_else(|| Error {
            kind: ErrorKind::FuelLimit,
            span: span.clone(),
        })?;
        Ok(())
    }

    fn expression(&mut self, term: &Expression, depth: u16) -> Result<Value, Error> {
        self.tick(&term.span)?;
        let error = |kind| Error {
            kind,
            span: term.span.clone(),
        };
        if depth >= self.depth_limit {
            return Err(error(ErrorKind::DepthLimit));
        }
        let next = depth + 1;
        match &term.kind {
            Kind::Value(value) => copy_value(&mut self.fuel, value, &term.span),
            Kind::Literal(key, source) => {
                self.invoke(ProgramKey::Literal(*key), [Some(source)], &term.span, next)
            }
            Kind::Attribute(key, arguments) => self.invoke(
                ProgramKey::Attribute(*key),
                arguments.iter().map(Option::as_ref),
                &term.span,
                next,
            ),
            Kind::Call {
                target,
                parameter_count,
                arguments,
            } => {
                let mut values = vec![None; *parameter_count];
                for (slot, argument) in arguments {
                    values[*slot] = Some(self.expression(argument, next)?);
                }
                self.invoke(
                    ProgramKey::Callable(*target),
                    values.iter().map(Option::as_ref),
                    &term.span,
                    next,
                )
            }
            Kind::WriteBack { call, writes } => self.write_back(call, writes, &term.span, next),
            Kind::Mutate(place, value) => self.mutate(place, value, &term.span, next),
            Kind::Local(name, fallback) => match self
                .locals
                .iter()
                .rev()
                .find(|(binding, _)| binding == name)
            {
                Some((_, value)) => copy_value(&mut self.fuel, value, &term.span),
                None => match fallback {
                    Some(crate::semantic::DefKey::Item(key)) => {
                        self.invoke(ProgramKey::Constant(*key), [], &term.span, next)
                    }
                    _ => Err(error(ErrorKind::Unsupported)),
                },
            },
            Kind::Block(statements, tail) => {
                let start = self.locals.len();
                let result = self.block(statements, tail.as_deref(), next);
                self.locals.truncate(start);
                result
            }
            Kind::If { condition, yes, no } => match self.expression(condition, next)? {
                Value::Boolean(true) => self.expression(yes, next),
                Value::Boolean(false) => self.optional(no.as_deref(), next),
                _ => Err(error(ErrorKind::Unsupported)),
            },
            Kind::Match(scrutinee, arms) => {
                let value = self.expression(scrutinee, next)?;
                for arm in arms {
                    let start = self.locals.len();
                    let result = self.arm(arm, &value, next);
                    self.locals.truncate(start);
                    if let Some(value) = result? {
                        return Ok(value);
                    }
                }
                Err(error(ErrorKind::Unsupported))
            }
            Kind::Invoke(intrinsic, arguments) if intrinsic.needs_expression_args() => {
                self.test_intrinsic(*intrinsic, arguments, &term.span, next)
            }
            Kind::Invoke(intrinsic, arguments) => {
                let arguments = arguments
                    .iter()
                    .map(|argument| self.expression(argument, next))
                    .collect::<Result<_, _>>()?;
                intrinsic.execute(arguments, self.resource).map_err(error)
            }
            Kind::Host(key, arguments) => {
                let arguments = arguments
                    .iter()
                    .map(|argument| self.expression(argument, next))
                    .collect::<Result<_, _>>()?;
                (self.host)(*key, arguments).map_err(error)
            }
            Kind::Reflect {
                request,
                ty,
                item,
                from,
            } => {
                let item = item
                    .as_deref()
                    .map(|item| self.expression(item, next))
                    .transpose()?;
                let value =
                    (self.inspect_type)(*request, ty, item.as_ref(), *from).map_err(error)?;
                copy_value(&mut self.fuel, &value, &term.span)
            }
            Kind::List(items) => items
                .iter()
                .map(|item| self.expression(item, next))
                .collect::<Result<_, _>>()
                .map(Value::List),
            Kind::Map(items) => items
                .iter()
                .map(|(key, value)| {
                    Ok((self.expression(key, next)?, self.expression(value, next)?))
                })
                .collect::<Result<_, _>>()
                .map(Value::Map),
            Kind::Variant(owner, name, arguments) => {
                let arguments = arguments
                    .iter()
                    .map(|(label, value)| Ok((*label, self.expression(value, next)?)))
                    .collect::<Result<_, _>>()?;
                Ok(Value::TypedVariant {
                    owner: *owner,
                    name: *name,
                    arguments,
                })
            }
            Kind::Record(owner, fields) => {
                let fields = fields
                    .iter()
                    .map(|(name, value)| Ok((*name, self.expression(value, next)?)))
                    .collect::<Result<_, _>>()?;
                Ok(Value::Record {
                    owner: *owner,
                    fields,
                })
            }
            Kind::Field(record, field) => {
                let Value::Record { fields, .. } = self.expression(record, next)? else {
                    return Err(error(ErrorKind::Unsupported));
                };
                fields
                    .into_iter()
                    .find(|(name, _)| name == field)
                    .map(|(_, value)| value)
                    .ok_or_else(|| error(ErrorKind::Unsupported))
            }
        }
    }

    fn test_intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        arguments: &[Expression],
        span: &Range<usize>,
        depth: u16,
    ) -> Result<Value, Error> {
        let error = |kind| Error {
            kind,
            span: span.clone(),
        };
        match intrinsic {
            Intrinsic::ExpectThrows => {
                let [body] = arguments else {
                    return Err(error(ErrorKind::Unsupported));
                };
                match self.expression(body, depth) {
                    Ok(_) => Err(error(ErrorKind::Assertion(Box::new(AssertionFailure {
                        message: Some("expected a throw".into()),
                        condition: None,
                        left: None,
                        right: None,
                        detail: None,
                    })))),
                    Err(Error {
                        kind: ErrorKind::Thrown { value, .. },
                        ..
                    }) => Ok(*value),
                    Err(other) => Err(other),
                }
            }
            Intrinsic::Fail => {
                let message = match arguments {
                    [message] => match self.expression(message, depth)? {
                        Value::String(text) => Some(text),
                        _ => return Err(error(ErrorKind::Unsupported)),
                    },
                    _ => return Err(error(ErrorKind::Unsupported)),
                };
                Err(error(ErrorKind::Assertion(Box::new(AssertionFailure {
                    message,
                    condition: None,
                    left: None,
                    right: None,
                    detail: None,
                }))))
            }
            Intrinsic::Assert | Intrinsic::Check => {
                let (condition_expr, message) = match arguments {
                    [condition] => (condition, None),
                    [condition, message] => {
                        let message = match self.expression(message, depth)? {
                            Value::String(text) if text.is_empty() => None,
                            Value::String(text) => Some(text),
                            _ => return Err(error(ErrorKind::Unsupported)),
                        };
                        (condition, message)
                    }
                    _ => return Err(error(ErrorKind::Unsupported)),
                };
                match self.expression(condition_expr, depth)? {
                    Value::Boolean(true) => Ok(Value::Unit),
                    Value::Boolean(false) => {
                        let detail = self.condition_operands(condition_expr, depth)?;
                        let failure = SoftFailure {
                            failure: AssertionFailure {
                                message,
                                condition: Some(condition_expr.span.clone()),
                                left: None,
                                right: None,
                                detail: if detail.is_empty() {
                                    None
                                } else {
                                    Some(detail)
                                },
                            },
                            span: span.clone(),
                        };
                        self.finish_assertion(intrinsic == Intrinsic::Check, failure)
                    }
                    _ => Err(error(ErrorKind::Unsupported)),
                }
            }
            Intrinsic::AssertEq | Intrinsic::AssertNe | Intrinsic::CheckEq | Intrinsic::CheckNe => {
                let [actual_expr, expected_expr] = arguments else {
                    return Err(error(ErrorKind::Unsupported));
                };
                let actual = self.expression(actual_expr, depth)?;
                let expected = self.expression(expected_expr, depth)?;
                let equal = actual == expected;
                let want_equal = matches!(intrinsic, Intrinsic::AssertEq | Intrinsic::CheckEq);
                if equal == want_equal {
                    return Ok(Value::Unit);
                }
                let soft = matches!(intrinsic, Intrinsic::CheckEq | Intrinsic::CheckNe);
                let headline = if want_equal {
                    "values are not equal"
                } else {
                    "values are equal"
                };
                let pretty = format::wants_line_diff(&actual, &expected);
                let left_debug = format::debug_value(&actual, pretty);
                let right_debug = format::debug_value(&expected, pretty);
                let detail = if want_equal {
                    Some(format::equality_diff(&actual, &expected))
                } else {
                    Some(format!("both sides:\n  {left_debug}"))
                };
                let failure = SoftFailure {
                    failure: AssertionFailure {
                        message: Some(headline.into()),
                        condition: None,
                        left: Some((actual_expr.span.clone(), left_debug)),
                        right: Some((expected_expr.span.clone(), right_debug)),
                        detail,
                    },
                    span: span.clone(),
                };
                self.finish_assertion(soft, failure)
            }
            _ => Err(error(ErrorKind::Unsupported)),
        }
    }

    fn finish_assertion(&mut self, soft: bool, failure: SoftFailure) -> Result<Value, Error> {
        if soft {
            self.soft_failures.push(failure);
            Ok(Value::Unit)
        } else {
            Err(Error {
                kind: ErrorKind::Assertion(Box::new(failure.failure)),
                span: failure.span,
            })
        }
    }

    /// Debug forms of call operands when `assert`/`check` fails on a call expression.
    fn condition_operands(&mut self, condition: &Expression, depth: u16) -> Result<String, Error> {
        let arguments: Vec<&Expression> = match &condition.kind {
            Kind::Invoke(_, arguments) => arguments.iter().collect(),
            Kind::Call { arguments, .. } => {
                arguments.iter().map(|(_, argument)| argument).collect()
            }
            _ => return Ok(String::new()),
        };
        if arguments.is_empty() {
            return Ok(String::new());
        }
        let mut lines = Vec::new();
        for argument in arguments {
            let value = self.expression(argument, depth)?;
            lines.push(format!("  {}", format::debug_value(&value, false)));
        }
        Ok(lines.join("\n"))
    }

    /// A call whose writable arguments are stored back into their places.
    /// Kept out of line so the recursive expression frame stays small.
    #[inline(never)]
    fn write_back(
        &mut self,
        call: &Expression,
        writes: &[(usize, Place)],
        span: &Range<usize>,
        depth: u16,
    ) -> Result<Value, Error> {
        let Kind::Call {
            target,
            parameter_count,
            arguments,
        } = &call.kind
        else {
            return Err(Error {
                kind: ErrorKind::Unsupported,
                span: span.clone(),
            });
        };
        let mut values = vec![None; *parameter_count];
        for (slot, argument) in arguments {
            values[*slot] = Some(self.expression(argument, depth)?);
        }
        let keep: Vec<usize> = writes.iter().map(|(slot, _)| *slot).collect();
        let (result, finals) = self.invoke_keeping(
            ProgramKey::Callable(*target),
            values.iter().map(Option::as_ref),
            &keep,
            span,
            depth,
        )?;
        for ((_, place), value) in writes.iter().zip(finals) {
            self.assign(place, value, span)?;
        }
        Ok(result)
    }

    #[inline(never)]
    fn mutate(
        &mut self,
        place: &Place,
        value: &Expression,
        span: &Range<usize>,
        depth: u16,
    ) -> Result<Value, Error> {
        let value = self.expression(value, depth)?;
        self.assign(place, value, span)?;
        Ok(Value::Unit)
    }

    fn arm(&mut self, arm: &Arm, value: &Value, depth: u16) -> Result<Option<Value>, Error> {
        if !self.matches(&arm.pattern, value, &arm.value.span, depth)? {
            return Ok(None);
        }
        if let Some(guard) = &arm.guard {
            match self.expression(guard, depth)? {
                Value::Boolean(true) => {}
                Value::Boolean(false) => return Ok(None),
                _ => {
                    return Err(Error {
                        kind: ErrorKind::Unsupported,
                        span: guard.span.clone(),
                    });
                }
            }
        }
        self.expression(&arm.value, depth).map(Some)
    }

    fn matches(
        &mut self,
        pattern: &Pattern,
        value: &Value,
        span: &Range<usize>,
        depth: u16,
    ) -> Result<bool, Error> {
        self.tick(span)?;
        if depth >= self.depth_limit {
            return Err(Error {
                kind: ErrorKind::DepthLimit,
                span: span.clone(),
            });
        }
        Ok(match pattern {
            Pattern::Wildcard => true,
            Pattern::Binding(name) => {
                self.locals
                    .push((*name, copy_value(&mut self.fuel, value, span)?));
                true
            }
            Pattern::Alias(name, pattern) => {
                if !self.matches(pattern, value, span, depth + 1)? {
                    return Ok(false);
                }
                self.locals
                    .push((*name, copy_value(&mut self.fuel, value, span)?));
                true
            }
            Pattern::Literal(expected) => expected == value,
            Pattern::Variant {
                owner,
                name,
                fields,
                rest,
            } => {
                let (actual_owner, actual, arguments) = match value {
                    Value::TypedVariant {
                        owner: actual_owner,
                        name: actual,
                        arguments,
                    } => (Some(actual_owner), actual, arguments.as_slice()),
                    // Host / `nieve run` injects untyped variants (name + payload only).
                    Value::Variant {
                        name: actual,
                        arguments,
                    } => (None, actual, arguments.as_slice()),
                    _ => return Ok(false),
                };
                if actual_owner.is_some_and(|actual_owner| owner != actual_owner)
                    || name != actual
                    || !rest && fields.len() != arguments.len()
                {
                    return Ok(false);
                }
                for (index, (label, pattern)) in fields.iter().enumerate() {
                    let argument = match label {
                        Some(label) => arguments
                            .iter()
                            .find(|(argument, _)| *argument == Some(*label)),
                        None => arguments.get(index),
                    };
                    let Some((_, argument)) = argument else {
                        return Ok(false);
                    };
                    if !self.matches(pattern, argument, span, depth + 1)? {
                        return Ok(false);
                    }
                }
                true
            }
        })
    }

    fn optional(&mut self, term: Option<&Expression>, depth: u16) -> Result<Value, Error> {
        term.map_or(Ok(Value::Unit), |term| self.expression(term, depth))
    }

    /// Store `value` in a local or a field path inside one.
    fn assign(&mut self, place: &Place, value: Value, span: &Range<usize>) -> Result<(), Error> {
        let unsupported = || Error {
            kind: ErrorKind::Unsupported,
            span: span.clone(),
        };
        let mut target: &mut Value = self
            .locals
            .iter_mut()
            .rev()
            .find(|(binding, _)| *binding == place.name)
            .map(|(_, value)| value)
            .ok_or_else(unsupported)?;
        for field in &place.fields {
            let Value::Record { fields, .. } = target else {
                return Err(unsupported());
            };
            target = fields
                .iter_mut()
                .find(|(name, _)| name == field)
                .map(|(_, value)| value)
                .ok_or_else(unsupported)?;
        }
        *target = value;
        Ok(())
    }

    fn invoke<'value>(
        &mut self,
        key: ProgramKey,
        arguments: impl IntoIterator<Item = Option<&'value Value>, IntoIter: ExactSizeIterator>,
        span: &Range<usize>,
        depth: u16,
    ) -> Result<Value, Error> {
        self.invoke_keeping(key, arguments, &[], span, depth)
            .map(|(value, _)| value)
    }

    /// Invoke a program and also return the final values of the parameters in `keep`, for
    /// `var` write-back. Nieve's exclusive access makes copying in and out exact.
    fn invoke_keeping<'value>(
        &mut self,
        key: ProgramKey,
        arguments: impl IntoIterator<Item = Option<&'value Value>, IntoIter: ExactSizeIterator>,
        keep: &[usize],
        span: &Range<usize>,
        depth: u16,
    ) -> Result<(Value, Vec<Value>), Error> {
        let error = |kind| Error {
            kind,
            span: span.clone(),
        };
        let program = (self.program)(key).map_err(error)?;
        let arguments = arguments.into_iter();
        if arguments.len() != program.parameters.len() {
            return Err(error(ErrorKind::Unsupported));
        }
        let prior = std::mem::take(&mut self.locals);
        let mut positions = vec![None; program.parameters.len()];
        let result = (|| -> Result<(Value, Vec<Value>), Error> {
            for (index, (parameter, argument)) in
                program.parameters.iter().zip(arguments).enumerate()
            {
                let value = match argument {
                    Some(value) => {
                        let mut value = copy_value(&mut self.fuel, value, span)?;
                        self.resolve_constants(&mut value, span, depth)?;
                        value
                    }
                    None => self.expression(
                        parameter
                            .default
                            .as_ref()
                            .ok_or_else(|| error(ErrorKind::Unsupported))?,
                        depth,
                    )?,
                };
                if let Some(name) = parameter.name {
                    positions[index] = Some(self.locals.len());
                    self.locals.push((name, value));
                }
            }
            let value = self.expression(&program.body, depth)?;
            let finals = keep
                .iter()
                .map(|&slot| {
                    positions
                        .get(slot)
                        .copied()
                        .flatten()
                        .and_then(|position| self.locals.get(position))
                        .map(|(_, value)| value.clone())
                        .ok_or_else(|| error(ErrorKind::Unsupported))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((value, finals))
        })();
        self.locals = prior;
        result.map_err(|failure| error(failure.kind))
    }

    fn resolve_constants(
        &mut self,
        value: &mut Value,
        span: &Range<usize>,
        depth: u16,
    ) -> Result<(), Error> {
        match value {
            Value::Constant(crate::semantic::DefKey::Item(key)) => {
                *value = self.invoke(ProgramKey::Constant(*key), [], span, depth + 1)?;
            }
            Value::List(items) => {
                for item in items {
                    self.resolve_constants(item, span, depth + 1)?;
                }
            }
            Value::Map(items) => {
                for (key, value) in items {
                    self.resolve_constants(key, span, depth + 1)?;
                    self.resolve_constants(value, span, depth + 1)?;
                }
            }
            Value::Variant { arguments, .. } | Value::TypedVariant { arguments, .. } => {
                for (_, argument) in arguments {
                    self.resolve_constants(argument, span, depth + 1)?;
                }
            }
            Value::Record { fields, .. } => {
                for (_, field) in fields {
                    self.resolve_constants(field, span, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn block(
        &mut self,
        statements: &[Statement],
        tail: Option<&Expression>,
        depth: u16,
    ) -> Result<Value, Error> {
        for statement in statements {
            match statement {
                Statement::Bind(name, initializer) => {
                    let value = self.expression(initializer, depth)?;
                    self.locals.push((*name, value));
                }
                Statement::Assign(name, expression) => {
                    let value = self.expression(expression, depth)?;
                    let (_, binding) = self
                        .locals
                        .iter_mut()
                        .rev()
                        .find(|(binding, _)| binding == name)
                        .ok_or_else(|| Error {
                            kind: ErrorKind::Unsupported,
                            span: expression.span.clone(),
                        })?;
                    *binding = value;
                }
                Statement::Evaluate(expression) => {
                    self.expression(expression, depth)?;
                }
                Statement::For(name, iterable, body) => {
                    let Value::List(values) = self.expression(iterable, depth)? else {
                        return Err(Error {
                            kind: ErrorKind::Unsupported,
                            span: iterable.span.clone(),
                        });
                    };
                    for value in values {
                        self.tick(&body.span)?;
                        self.locals.push((*name, value));
                        let result = self.expression(body, depth);
                        self.locals.pop();
                        result?;
                    }
                }
            }
        }
        self.optional(tail, depth)
    }
}

/// Charge copies by the value they materialize. In a loop, one local can hold a collection
/// containing repeated copies of the previous iteration's value.
fn copy_value(fuel: &mut u32, value: &Value, span: &Range<usize>) -> Result<Value, Error> {
    let mut pending = vec![(value, 0)];
    while let Some((value, depth)) = pending.pop() {
        if depth >= DEPTH_LIMIT {
            return Err(Error {
                kind: ErrorKind::DepthLimit,
                span: span.clone(),
            });
        }
        let cost = match value {
            Value::String(text)
            | Value::TextLiteral(text)
            | Value::CharLiteral(text)
            | Value::BytesLiteral(text)
            | Value::CodeObject(text)
            | Value::IntegerLiteral(text)
            | Value::NumberLiteral(text) => u32::try_from(text.len() / 64)
                .unwrap_or(u32::MAX)
                .saturating_add(1),
            Value::Bytes(bytes) => u32::try_from(bytes.len() / 64)
                .unwrap_or(u32::MAX)
                .saturating_add(1),
            _ => 1,
        };
        *fuel = fuel.checked_sub(cost).ok_or_else(|| Error {
            kind: ErrorKind::FuelLimit,
            span: span.clone(),
        })?;
        let next = depth + 1;
        match value {
            Value::List(items) => pending.extend(items.iter().map(|item| (item, next))),
            Value::Map(items) => pending.extend(
                items
                    .iter()
                    .flat_map(|(key, value)| [(key, next), (value, next)]),
            ),
            Value::Variant { arguments, .. } | Value::TypedVariant { arguments, .. } => {
                pending.extend(arguments.iter().map(|(_, value)| (value, next)))
            }
            Value::Record { fields, .. } => {
                pending.extend(fields.iter().map(|(_, value)| (value, next)))
            }
            _ => {}
        }
    }
    Ok(value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(kind: Kind) -> Expression {
        Expression { kind, span: 4..7 }
    }

    #[test]
    fn limits_expression_nesting() {
        let mut expression = term(Kind::Value(Value::Unit));
        for _ in 0..DEPTH_LIMIT {
            expression = term(Kind::Block(Vec::new(), Some(Box::new(expression))));
        }
        assert!(matches!(
            evaluate(&expression),
            Err(Error {
                kind: ErrorKind::DepthLimit,
                ..
            })
        ));
    }

    #[test]
    fn a_loop_exhausts_fuel_before_running_indefinitely() {
        let values = || {
            term(Kind::List(
                (0..200).map(|_| term(Kind::Value(Value::Unit))).collect(),
            ))
        };
        let inner = term(Kind::Block(
            vec![Statement::For(
                Name::new("inner"),
                values(),
                term(Kind::Value(Value::Unit)),
            )],
            None,
        ));
        let root = term(Kind::Block(
            vec![Statement::For(Name::new("outer"), values(), inner)],
            None,
        ));
        assert!(matches!(
            evaluate(&root),
            Err(Error {
                kind: ErrorKind::FuelLimit,
                ..
            })
        ));
    }

    #[test]
    fn a_throw_carries_the_instructions_source_span() {
        let expression = term(Kind::Invoke(
            Intrinsic::Throw,
            vec![term(Kind::Value(Value::String("bad input".into())))],
        ));
        assert_eq!(
            evaluate(&expression),
            Err(Error {
                span: 4..7,
                kind: ErrorKind::Thrown {
                    message: Some("bad input".into()),
                    value: Box::new(Value::String("bad input".into())),
                }
            }),
        );
    }
}
