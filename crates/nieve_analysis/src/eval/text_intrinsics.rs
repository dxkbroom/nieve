//! Pure text operations used by compile-time evaluation and bytecode execution.

use nieve_base::Name;

use super::{ErrorKind, Intrinsic, Value};

#[derive(Debug, PartialEq)]
pub enum TextIntrinsicValue {
    Bool(bool),
    Integer { negative: bool, magnitude: u128 },
    Float(f64),
    String(String),
    Char(char),
    Bytes(Vec<u8>),
    Variant(String),
    List(Vec<Self>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum TextIntrinsicError {
    Unsupported,
    MalformedText,
    ValueLimit,
}

fn text_intrinsic(hook: &str) -> Option<Intrinsic> {
    let intrinsic = Intrinsic::from_hook(hook)?;
    use Intrinsic::*;
    matches!(
        intrinsic,
        Not | EqualBool
            | Concatenate
            | EqualString
            | LessString
            | GraphemeIsSingle
            | GraphemeOf
            | BytesIsHex
            | BytesFromHex
            | BytesIsBase64
            | BytesFromBase64
            | FormatInteger
            | FormatFloat32
            | FormatFloat64
            | QuoteString
            | QuoteChar
            | QuoteBytes
            | IsPositional
            | StringIsEmpty
            | StringGraphemeCount
            | StringLines
            | StringSplit
            | StringTrim
            | StringUpper
            | StringLower
            | StringByteCount
            | StringCharCount
            | StringContains
            | StringStartsWith
            | StringEndsWith
            | CharUpper
            | CharLower
            | CharIsAscii
            | CharIsAlphabetic
            | CharIsNumeric
            | CharIsWhitespace
            | CharScalar
            | FormatPad
            | FormatRadix
            | FormatFloat32Places
            | FormatFloat64Places
            | MarkdownEscape
            | EndsLine
            | BuilderNew
            | BuilderAppend
            | BuilderAppendChar
            | BuilderByteCount
            | BuilderIsEmpty
            | BuilderClear
            | BuilderBuild
    )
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
