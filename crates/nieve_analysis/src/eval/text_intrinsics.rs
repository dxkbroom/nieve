//! Pure text operations used by compile-time evaluation and bytecode execution.

use nieve_base::Name;

use super::{CompilerIntrinsic, ErrorKind, Intrinsic, Value};

pub use nieve_ir::execution::{TextIntrinsicError, TextIntrinsicValue};

fn text_intrinsic(hook: &str) -> Option<Intrinsic> {
    let intrinsic = Intrinsic::from_hook(hook)?;
    (intrinsic.implementation() == nieve_ir::intrinsic::IntrinsicImplementation::Value)
        .then_some(intrinsic)
}

pub fn is_text_intrinsic(hook: &str) -> bool {
    text_intrinsic(hook).is_some()
}

/// Apply a deterministic text hook to values that have already been evaluated.
pub fn apply_text_intrinsic(
    hook: &str,
    arguments: Vec<TextIntrinsicValue>,
) -> Result<TextIntrinsicValue, TextIntrinsicError> {
    let intrinsic = text_intrinsic(hook).ok_or(TextIntrinsicError::Unsupported)?;
    let arguments = arguments.into_iter().map(to_value).collect();
    let output = intrinsic
        .execute(arguments, &|_| None)
        .map_err(|error| match error {
            ErrorKind::ValueLimit => TextIntrinsicError::ValueLimit,
            ErrorKind::MalformedText => TextIntrinsicError::MalformedText,
            _ => TextIntrinsicError::Unsupported,
        })?;
    from_value(output)
}

fn to_value(value: TextIntrinsicValue) -> Value {
    match value {
        TextIntrinsicValue::Bool(value) => Value::Boolean(value),
        TextIntrinsicValue::Integer {
            negative,
            magnitude,
        } => Value::Integer {
            negative,
            magnitude,
        },
        TextIntrinsicValue::Float(value) => Value::Float(value.to_bits()),
        TextIntrinsicValue::String(value) => Value::String(value),
        TextIntrinsicValue::Char(value) => Value::Char(value),
        TextIntrinsicValue::Bytes(value) => Value::Bytes(value),
        TextIntrinsicValue::Variant(value) => Value::Variant {
            name: Name::new(&value),
            arguments: Vec::new(),
        },
        TextIntrinsicValue::List(values) => Value::List(values.into_iter().map(to_value).collect()),
    }
}

fn from_value(value: Value) -> Result<TextIntrinsicValue, TextIntrinsicError> {
    Ok(match value {
        Value::Boolean(value) => TextIntrinsicValue::Bool(value),
        Value::Integer {
            negative,
            magnitude,
        } => TextIntrinsicValue::Integer {
            negative,
            magnitude,
        },
        Value::Float(bits) => TextIntrinsicValue::Float(f64::from_bits(bits)),
        Value::String(value) => TextIntrinsicValue::String(value),
        Value::Char(value) => TextIntrinsicValue::Char(value),
        Value::Bytes(value) => TextIntrinsicValue::Bytes(value),
        Value::List(values) => TextIntrinsicValue::List(
            values
                .into_iter()
                .map(from_value)
                .collect::<Result<_, _>>()?,
        ),
        _ => return Err(TextIntrinsicError::Unsupported),
    })
}
