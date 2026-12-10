//! Implementations explicitly available in the compile-time phase.

use super::{ErrorKind, ReadResource, Reflection, Value};
use crate::semantic::literals;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Intrinsic {
    AddInt64,
    SubtractInt64,
    MultiplyInt64,
    DivideInt64,
    EqualInt64,
    LessInt64,
    EqualBool,
    Not,
    Concatenate,
    EqualString,
    LessString,
    DecodeText,
    DecodeChar,
    DecodeBytes,
    IntegerFits,
    IntegerValue,
    Float32Value,
    Float64Value,
    FindResource,
    ReadResource,
    ModuleCodeObject,
    ReflectFields,
    ReflectGet,
    ReflectIsVariant,
    ReflectVariants,
    ReflectAttributes,
    ReflectItemsWith,
    Throw,
    TypeTest,
    Widen,
}

impl Intrinsic {
    pub(crate) fn from_hook(hook: &str) -> Option<Self> {
        Some(match hook {
            "int64.add" => Self::AddInt64,
            "int64.subtract" => Self::SubtractInt64,
            "int64.multiply" => Self::MultiplyInt64,
            "int64.divide" => Self::DivideInt64,
            "int64.equals" => Self::EqualInt64,
            "int64.less_than" => Self::LessInt64,
            "bool.equals" => Self::EqualBool,
            "control.not" => Self::Not,
            "string.concat" => Self::Concatenate,
            "string.equals" => Self::EqualString,
            "string.less_than" => Self::LessString,
            "literal.decode_text" => Self::DecodeText,
            "literal.decode_char" => Self::DecodeChar,
            "literal.decode_bytes" => Self::DecodeBytes,
            "literal.integer_fits" => Self::IntegerFits,
            "literal.integer_value" => Self::IntegerValue,
            "literal.float32_value" => Self::Float32Value,
            "literal.float64_value" => Self::Float64Value,
            "resource.find" => Self::FindResource,
            "resource.read" => Self::ReadResource,
            "resource.module" => Self::ModuleCodeObject,
            "reflect.fields" => Self::ReflectFields,
            "reflect.get" => Self::ReflectGet,
            "reflect.is_variant" => Self::ReflectIsVariant,
            "reflect.variants" => Self::ReflectVariants,
            "reflect.attributes" => Self::ReflectAttributes,
            "reflect.items_with" => Self::ReflectItemsWith,
            "control.throw" | "control.throw_report" => Self::Throw,
            "control.is" => Self::TypeTest,
            "type.widen" => Self::Widen,
            _ => return None,
        })
    }

    pub(crate) fn reflection(self) -> Option<Reflection> {
        match self {
            Self::ReflectFields => Some(Reflection::Fields),
            Self::ReflectVariants => Some(Reflection::Variants),
            Self::ReflectAttributes => Some(Reflection::Attributes),
            Self::ReflectItemsWith => Some(Reflection::ItemsWith),
            _ => None,
        }
    }

    pub(super) fn execute(
        self,
        arguments: Vec<Value>,
        resource: &ReadResource<'_>,
    ) -> Result<Value, ErrorKind> {
        match (self, arguments.as_slice()) {
            (Self::Widen, [value]) => Ok(value.clone()),
            (Self::FindResource, [Value::String(name)]) => {
                resource(name).ok_or_else(|| ErrorKind::MissingResource(name.clone()))?;
                Ok(Value::Resource(nieve_base::Name::new(name)))
            }
            (Self::ReadResource, [Value::Resource(name)]) => {
                let text = resource(name.as_str())
                    .ok_or_else(|| ErrorKind::MissingResource(name.to_string()))?;
                if text.len() > 1_048_576 {
                    return Err(ErrorKind::ValueLimit);
                }
                Ok(Value::String(text.to_string()))
            }
            (Self::ModuleCodeObject, [Value::String(module)]) => {
                Ok(Value::CodeObject(module.clone()))
            }
            (Self::Throw, [value]) => {
                let message = match value {
                    Value::String(message) => Some(message.clone()),
                    Value::Variant { name, .. } | Value::TypedVariant { name, .. } => {
                        Some(name.to_string())
                    }
                    Value::Record { owner, .. } => Some(owner.name.to_string()),
                    _ => None,
                };
                Err(ErrorKind::Thrown(message))
            }
            (Self::Not, [Value::Boolean(value)]) => Ok(Value::Boolean(!value)),
            (Self::DecodeText, [Value::TextLiteral(source)]) => {
                crate::semantic::literals::string_value(source)
                    .map(Value::String)
                    .ok_or(ErrorKind::MalformedText)
            }
            (Self::DecodeChar, [Value::CharLiteral(source)]) => {
                match crate::semantic::literals::decode(source) {
                    Ok(crate::semantic::literals::Decoded::Char(value)) => Ok(Value::Char(value)),
                    _ => Err(ErrorKind::MalformedText),
                }
            }
            (Self::DecodeBytes, [Value::BytesLiteral(source)]) => {
                match crate::semantic::literals::decode(source) {
                    Ok(crate::semantic::literals::Decoded::Bytes(value)) => Ok(Value::Bytes(value)),
                    _ => Err(ErrorKind::MalformedText),
                }
            }
            (
                Self::IntegerFits,
                [
                    Value::IntegerLiteral(source),
                    Value::String(min),
                    Value::String(max),
                ],
            ) => {
                let min = literals::integer_token(min).ok_or(ErrorKind::Unsupported)?;
                let max = literals::integer_token(max).ok_or(ErrorKind::Unsupported)?;
                let fits = literals::integer_token(source).is_some_and(|value| {
                    (!value.0 || min.0)
                        && compare_integers(value, min).is_ge()
                        && compare_integers(value, max).is_le()
                });
                Ok(Value::Boolean(fits))
            }
            (Self::IntegerValue, [Value::IntegerLiteral(source)]) => {
                let (negative, magnitude) =
                    literals::integer_token(source).ok_or(ErrorKind::Overflow)?;
                Ok(Value::Integer {
                    negative: negative && magnitude != 0,
                    magnitude,
                })
            }
            (Self::Float32Value | Self::Float64Value, [Value::NumberLiteral(source)]) => {
                let value = float_value(source, self == Self::Float32Value)?;
                Ok(Value::Float(value.to_bits()))
            }
            (Self::EqualBool, [Value::Boolean(left), Value::Boolean(right)]) => {
                Ok(Value::Boolean(left == right))
            }
            (Self::EqualString, [Value::String(left), Value::String(right)]) => {
                Ok(Value::Boolean(left == right))
            }
            (Self::LessString, [Value::String(left), Value::String(right)]) => {
                Ok(Value::Boolean(left < right))
            }
            (Self::Concatenate, [Value::String(left), Value::String(right)]) => {
                let size = left.len().saturating_add(right.len());
                if size > 1_048_576 {
                    return Err(ErrorKind::ValueLimit);
                }
                let mut value = String::with_capacity(size);
                value.push_str(left);
                value.push_str(right);
                Ok(Value::String(value))
            }
            (operation, [left @ Value::Integer { .. }, right @ Value::Integer { .. }]) => {
                operation.integer_binary(int64(left)?, int64(right)?)
            }
            _ => Err(ErrorKind::Unsupported),
        }
    }

    fn integer_binary(self, left: i64, right: i64) -> Result<Value, ErrorKind> {
        let value = match self {
            Self::AddInt64 => left.checked_add(right),
            Self::SubtractInt64 => left.checked_sub(right),
            Self::MultiplyInt64 => left.checked_mul(right),
            Self::DivideInt64 if right == 0 => return Err(ErrorKind::DivideByZero),
            Self::DivideInt64 => left.checked_div(right),
            Self::EqualInt64 => return Ok(Value::Boolean(left == right)),
            Self::LessInt64 => return Ok(Value::Boolean(left < right)),
            _ => return Err(ErrorKind::Unsupported),
        }
        .ok_or(ErrorKind::Overflow)?;
        Ok(Value::Integer {
            negative: value < 0,
            magnitude: value.unsigned_abs().into(),
        })
    }
}

fn int64(value: &Value) -> Result<i64, ErrorKind> {
    let Value::Integer {
        negative,
        magnitude,
    } = *value
    else {
        return Err(ErrorKind::Unsupported);
    };
    signed_int64(negative, magnitude).ok_or(ErrorKind::Overflow)
}

pub(super) fn signed_int64(negative: bool, magnitude: u128) -> Option<i64> {
    let magnitude = i128::try_from(magnitude).ok()?;
    i64::try_from(if negative { -magnitude } else { magnitude }).ok()
}

pub(super) fn float_value(source: &str, narrow: bool) -> Result<f64, ErrorKind> {
    if !literals::is_decimal(source) {
        return Err(ErrorKind::NonDecimal);
    }
    let digits = literals::without_separators(source);
    let value = if narrow {
        digits.parse::<f32>().map(f64::from)
    } else {
        digits.parse::<f64>()
    };
    value
        .ok()
        .filter(|value| value.is_finite())
        .ok_or(ErrorKind::Overflow)
}

fn compare_integers(
    (left_negative, left): (bool, u128),
    (right_negative, right): (bool, u128),
) -> std::cmp::Ordering {
    match (left_negative && left != 0, right_negative && right != 0) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (true, true) => right.cmp(&left),
        (false, false) => left.cmp(&right),
    }
}
