//! Implementations explicitly available in the compile-time phase.

use super::{ErrorKind, ReadResource, Reflection, Value};
use crate::semantic::literals;

pub(crate) use nieve_ir::intrinsic::Intrinsic;

pub(crate) trait CompilerIntrinsic {
    fn reflection(self) -> Option<Reflection>;

    fn execute(
        self,
        arguments: Vec<Value>,
        resource: &ReadResource<'_>,
    ) -> Result<Value, ErrorKind>;
}

impl CompilerIntrinsic for Intrinsic {
    fn reflection(self) -> Option<Reflection> {
        match self {
            Self::ReflectFields => Some(Reflection::Fields),
            Self::ReflectVariants => Some(Reflection::Variants),
            Self::ReflectAttributes => Some(Reflection::Attributes),
            Self::ReflectItemsWith => Some(Reflection::ItemsWith),
            _ => None,
        }
    }

    fn execute(
        self,
        arguments: Vec<Value>,
        resource: &ReadResource<'_>,
    ) -> Result<Value, ErrorKind> {
        match (self, arguments.as_slice()) {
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
                if let Value::Record { fields, .. } = value {
                    let field = |wanted: &str| {
                        fields
                            .iter()
                            .find(|(name, _)| name.as_str() == wanted)
                            .map(|(_, value)| value)
                    };
                    let count = |value: Option<&Value>| match value {
                        Some(Value::Integer {
                            negative: false,
                            magnitude,
                        }) => usize::try_from(*magnitude).ok(),
                        _ => None,
                    };
                    if let Some(Value::String(message)) = field("message")
                        && let Some(start) = count(field("start"))
                        && let Some(length) = count(field("length"))
                    {
                        return Err(ErrorKind::ThrownRange(message.to_string(), start, length));
                    }
                }
                let message = match value {
                    Value::String(message) => Some(message.clone()),
                    Value::Variant {
                        name, arguments, ..
                    }
                    | Value::TypedVariant {
                        name, arguments, ..
                    } => Some(match arguments.as_slice() {
                        // A variant carrying one message, such as `Malformed("...")`, shows it.
                        [(_, Value::String(detail))] => format!("{name}: {detail}"),
                        _ => name.to_string(),
                    }),
                    Value::Record { owner, .. } => Some(owner.name.to_string()),
                    _ => None,
                };
                Err(ErrorKind::Thrown { message })
            }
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
            _ => Err(ErrorKind::Unsupported),
        }
    }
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
