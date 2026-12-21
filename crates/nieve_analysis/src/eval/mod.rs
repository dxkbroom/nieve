//! Evaluate checked compile-time expressions without a session, host, or runtime environment.

pub(crate) mod format;
mod intrinsic;
pub(crate) mod text_intrinsics;
pub(crate) mod vm;

use std::{ops::Range, sync::Arc};

use crate::Code;
use nieve_base::Name;
use nieve_ir::hir::HirLiteral;

pub(crate) use crate::semantic::constant::ConstValue as Value;
pub(crate) use intrinsic::{CompilerIntrinsic, Intrinsic};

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
    RuntimeDefault,
    MissingResource(String),
    InvalidReflection,
    ReflectionCycle,
    Thrown {
        message: Option<String>,
    },
    /// A thrown record with `message`, `start` and `length` fields, such as `SegmentError`:
    /// the message and a range of decoded characters.
    ThrownRange(String, usize, usize),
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
    pub(crate) mutable: bool,
    pub(crate) default: Option<Result<Expression, ErrorKind>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ProgramKey {
    Literal(crate::semantic::BodyKey),
    Attribute(crate::semantic::ItemKey),
    Constant(crate::semantic::ItemKey),
    Callable(crate::semantic::BodyKey),
}

pub(crate) fn runtime_integer_fits(negative: bool, magnitude: u128) -> bool {
    intrinsic::signed_int64(negative, magnitude).is_some()
        || (!negative && u64::try_from(magnitude).is_ok())
}

pub(crate) fn runtime_integer(negative: bool, magnitude: u128) -> Option<HirLiteral> {
    intrinsic::signed_int64(negative, magnitude)
        .map(|value| HirLiteral::Int(value.to_string().into()))
        .or_else(|| {
            if negative {
                return None;
            }
            u64::try_from(magnitude).ok().map(HirLiteral::WideUInt)
        })
}

pub(crate) fn evaluate(expression: &Expression) -> Result<Value, Error> {
    vm::evaluate(
        expression,
        &|_| Err(ErrorKind::Unsupported),
        &|_| None,
        &|_, _, _, _| Err(ErrorKind::InvalidReflection),
    )
    .unwrap_or_else(|| {
        Err(Error {
            kind: ErrorKind::Unsupported,
            span: expression.span.clone(),
        })
    })
}

pub(crate) type ReadResource<'a> = dyn Fn(&str) -> Option<Arc<str>> + 'a;
pub(crate) type InspectType<'a> = dyn Fn(Reflection, &crate::semantic::Type, Option<&Value>, usize) -> Result<Arc<Value>, ErrorKind>
    + 'a;

fn charge_value(fuel: &mut u32, value: &Value, span: &Range<usize>) -> Result<(), Error> {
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
    Ok(())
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
                }
            }),
        );
    }
}
