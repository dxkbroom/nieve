//! Implementations explicitly available in the compile-time phase.

use super::{ErrorKind, Value};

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
    Throw,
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
            "control.throw" => Self::Throw,
            _ => return None,
        })
    }

    pub(super) fn execute(self, arguments: Vec<Value>) -> Result<Value, ErrorKind> {
        match (self, arguments.as_slice()) {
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
    let magnitude = i128::try_from(magnitude).map_err(|_| ErrorKind::Overflow)?;
    i64::try_from(if negative { -magnitude } else { magnitude }).map_err(|_| ErrorKind::Overflow)
}
