//! Implementations explicitly available in the compile-time phase.

use super::{ErrorKind, ReadResource, Reflection, Value};
use crate::semantic::literals;
use nieve_base::Name;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Intrinsic {
    AddInt64,
    SubtractInt64,
    MultiplyInt64,
    DivideInt64,
    EqualInt64,
    LessInt64,
    WrappingAddInt64,
    WrappingSubtractInt64,
    WrappingMultiplyInt64,
    CheckedAddInt64,
    CheckedSubtractInt64,
    CheckedMultiplyInt64,
    AddUInt64,
    SubtractUInt64,
    MultiplyUInt64,
    DivideUInt64,
    EqualUInt64,
    LessUInt64,
    AddUInt8,
    SubtractUInt8,
    MultiplyUInt8,
    DivideUInt8,
    EqualUInt8,
    LessUInt8,
    AddFloat64,
    SubtractFloat64,
    MultiplyFloat64,
    DivideFloat64,
    EqualFloat64,
    LessFloat64,
    EqualBool,
    Not,
    Concatenate,
    EqualString,
    LessString,
    DecodeText,
    DecodeChar,
    DecodeBytes,
    GraphemeIsSingle,
    GraphemeOf,
    BytesIsHex,
    BytesFromHex,
    BytesIsBase64,
    BytesFromBase64,
    FormatInteger,
    FormatFloat32,
    FormatFloat64,
    QuoteString,
    QuoteChar,
    QuoteBytes,
    IsPositional,
    StringIsEmpty,
    BuilderNew,
    BuilderAppend,
    BuilderAppendChar,
    BuilderByteCount,
    BuilderIsEmpty,
    BuilderClear,
    BuilderBuild,
    StringGraphemeCount,
    StringLines,
    StringSplit,
    StringTrim,
    StringUpper,
    StringLower,
    CharUpper,
    CharLower,
    CharIsAscii,
    CharIsAlphabetic,
    CharIsNumeric,
    CharIsWhitespace,
    CharScalar,
    FormatPad,
    FormatRadix,
    FormatFloat32Places,
    FormatFloat64Places,
    StringByteCount,
    StringCharCount,
    StringContains,
    StringStartsWith,
    StringEndsWith,
    MarkdownEscape,
    EndsLine,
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
    Assert,
    AssertEq,
    AssertNe,
    Check,
    CheckEq,
    CheckNe,
    Fail,
    ExpectThrows,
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
            "int64.wrapping_add" => Self::WrappingAddInt64,
            "int64.wrapping_subtract" => Self::WrappingSubtractInt64,
            "int64.wrapping_multiply" => Self::WrappingMultiplyInt64,
            "int64.checked_add" => Self::CheckedAddInt64,
            "int64.checked_subtract" => Self::CheckedSubtractInt64,
            "int64.checked_multiply" => Self::CheckedMultiplyInt64,
            "uint64.add" => Self::AddUInt64,
            "uint64.subtract" => Self::SubtractUInt64,
            "uint64.multiply" => Self::MultiplyUInt64,
            "uint64.divide" => Self::DivideUInt64,
            "uint64.equals" => Self::EqualUInt64,
            "uint64.less_than" => Self::LessUInt64,
            "uint8.add" => Self::AddUInt8,
            "uint8.subtract" => Self::SubtractUInt8,
            "uint8.multiply" => Self::MultiplyUInt8,
            "uint8.divide" => Self::DivideUInt8,
            "uint8.equals" => Self::EqualUInt8,
            "uint8.less_than" => Self::LessUInt8,
            "float64.add" => Self::AddFloat64,
            "float64.subtract" => Self::SubtractFloat64,
            "float64.multiply" => Self::MultiplyFloat64,
            "float64.divide" => Self::DivideFloat64,
            "float64.equals" => Self::EqualFloat64,
            "float64.less_than" => Self::LessFloat64,
            "bool.equals" => Self::EqualBool,
            "control.not" => Self::Not,
            "string.concat" => Self::Concatenate,
            "string.equals" => Self::EqualString,
            "string.less_than" => Self::LessString,
            "string.is_empty" => Self::StringIsEmpty,
            "string_builder.new" => Self::BuilderNew,
            "string_builder.append" => Self::BuilderAppend,
            "string_builder.append_char" => Self::BuilderAppendChar,
            "string_builder.byte_count" => Self::BuilderByteCount,
            "string_builder.is_empty" => Self::BuilderIsEmpty,
            "string_builder.clear" => Self::BuilderClear,
            "string_builder.build" => Self::BuilderBuild,
            "string.grapheme_count" => Self::StringGraphemeCount,
            "string.lines" => Self::StringLines,
            "string.split" => Self::StringSplit,
            "string.trim" => Self::StringTrim,
            "string.upper" => Self::StringUpper,
            "string.lower" => Self::StringLower,
            "char.upper" => Self::CharUpper,
            "char.lower" => Self::CharLower,
            "char.is_ascii" => Self::CharIsAscii,
            "char.is_alphabetic" => Self::CharIsAlphabetic,
            "char.is_numeric" => Self::CharIsNumeric,
            "char.is_whitespace" => Self::CharIsWhitespace,
            "char.scalar" => Self::CharScalar,
            "format.pad" => Self::FormatPad,
            "format.radix" => Self::FormatRadix,
            "format.float32_places" => Self::FormatFloat32Places,
            "format.float64_places" => Self::FormatFloat64Places,
            "string.byte_count" => Self::StringByteCount,
            "string.char_count" => Self::StringCharCount,
            "string.contains" => Self::StringContains,
            "string.starts_with" => Self::StringStartsWith,
            "string.ends_with" => Self::StringEndsWith,
            "literal.decode_text" => Self::DecodeText,
            "literal.decode_char" => Self::DecodeChar,
            "literal.decode_bytes" => Self::DecodeBytes,
            "grapheme.is_single" => Self::GraphemeIsSingle,
            "grapheme.of_checked" => Self::GraphemeOf,
            "bytes.is_hex" => Self::BytesIsHex,
            "bytes.from_hex" => Self::BytesFromHex,
            "bytes.is_base64" => Self::BytesIsBase64,
            "bytes.from_base64" => Self::BytesFromBase64,
            "format.integer" => Self::FormatInteger,
            "format.float32" => Self::FormatFloat32,
            "format.float64" => Self::FormatFloat64,
            "format.quote_string" => Self::QuoteString,
            "format.quote_char" => Self::QuoteChar,
            "format.quote_bytes" => Self::QuoteBytes,
            "format.is_positional" => Self::IsPositional,
            "format.markdown_escape" => Self::MarkdownEscape,
            "format.ends_line" => Self::EndsLine,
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
            "test.assert" => Self::Assert,
            "test.assert_eq" => Self::AssertEq,
            "test.assert_ne" => Self::AssertNe,
            "test.check" => Self::Check,
            "test.check_eq" => Self::CheckEq,
            "test.check_ne" => Self::CheckNe,
            "test.fail" => Self::Fail,
            "test.expect_throws" => Self::ExpectThrows,
            _ => return None,
        })
    }

    /// Intrinsics whose execution needs the argument expressions (spans or deferred bodies),
    /// not only evaluated values.
    pub(crate) fn needs_expression_args(self) -> bool {
        matches!(
            self,
            Self::Assert
                | Self::AssertEq
                | Self::AssertNe
                | Self::Check
                | Self::CheckEq
                | Self::CheckNe
                | Self::Fail
                | Self::ExpectThrows
        )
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
                Err(ErrorKind::Thrown {
                    message,
                    value: Box::new(value.clone()),
                })
            }
            (
                Self::Assert
                | Self::AssertEq
                | Self::AssertNe
                | Self::Check
                | Self::CheckEq
                | Self::CheckNe
                | Self::Fail
                | Self::ExpectThrows,
                _,
            ) => Err(ErrorKind::Unsupported),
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
            (Self::GraphemeIsSingle, [Value::String(text)]) => {
                use unicode_segmentation::UnicodeSegmentation;
                Ok(Value::Boolean(text.graphemes(true).count() == 1))
            }
            // A grapheme is held as its text; the type keeps it apart from `String`.
            (Self::GraphemeOf, [Value::String(text)]) => Ok(Value::String(text.clone())),
            (Self::BytesIsHex, [Value::String(text)]) => {
                Ok(Value::Boolean(hex_bytes(text).is_some()))
            }
            (Self::BytesFromHex, [Value::String(text)]) => hex_bytes(text)
                .map(Value::Bytes)
                .ok_or(ErrorKind::MalformedText),
            (Self::BytesIsBase64, [Value::String(text)]) => {
                Ok(Value::Boolean(base64_bytes(text).is_some()))
            }
            (Self::BytesFromBase64, [Value::String(text)]) => base64_bytes(text)
                .map(Value::Bytes)
                .ok_or(ErrorKind::MalformedText),
            (
                Self::FormatInteger,
                [
                    Value::Integer {
                        negative,
                        magnitude,
                    },
                ],
            ) => Ok(Value::String(super::format::integer(*negative, *magnitude))),
            (Self::FormatFloat32, [Value::Float(bits), Value::Boolean(debug)]) => {
                let value = f64::from_bits(*bits);
                // Float32 values are held widened; print the shortest text that reads back as
                // the same Float32.
                #[allow(clippy::cast_possible_truncation)]
                let narrow = value as f32;
                Ok(Value::String(super::format::float32(narrow, *debug)))
            }
            (Self::FormatFloat64, [Value::Float(bits), Value::Boolean(debug)]) => Ok(
                Value::String(super::format::float64(f64::from_bits(*bits), *debug)),
            ),
            (Self::QuoteString, [Value::String(text)]) => {
                Ok(Value::String(super::format::quote_string(text)))
            }
            (Self::QuoteChar, [Value::Char(value)]) => {
                Ok(Value::String(super::format::quote_char(*value)))
            }
            (Self::QuoteBytes, [Value::Bytes(bytes)]) => {
                Ok(Value::String(super::format::quote_bytes(bytes)))
            }
            (Self::BuilderNew, [..]) => Ok(Value::String(String::new())),
            (Self::BuilderAppend, [Value::String(built), Value::String(text)]) => {
                limited(format!("{built}{text}"))
            }
            (Self::BuilderAppendChar, [Value::String(built), Value::Char(value)]) => {
                limited(format!("{built}{value}"))
            }
            (Self::BuilderByteCount, [Value::String(built)]) => Ok(count_value(built.len())),
            (Self::BuilderIsEmpty, [Value::String(built)]) => Ok(Value::Boolean(built.is_empty())),
            (Self::BuilderClear, [Value::String(_)]) => Ok(Value::String(String::new())),
            (Self::BuilderBuild, [Value::String(built)]) => Ok(Value::String(built.clone())),
            (Self::StringGraphemeCount, [Value::String(text)]) => {
                use unicode_segmentation::UnicodeSegmentation;
                Ok(count_value(text.graphemes(true).count()))
            }
            (Self::StringLines, [Value::String(text)]) => Ok(Value::List(
                text.lines()
                    .map(|line| Value::String(line.to_owned()))
                    .collect(),
            )),
            (Self::StringSplit, [Value::String(text), Value::String(separator)]) => {
                Ok(Value::List(if separator.is_empty() {
                    vec![Value::String(text.clone())]
                } else {
                    text.split(separator.as_str())
                        .map(|part| Value::String(part.to_owned()))
                        .collect()
                }))
            }
            (Self::StringTrim, [Value::String(text)]) => Ok(Value::String(text.trim().to_owned())),
            (Self::StringUpper, [Value::String(text)]) => limited(text.to_uppercase()),
            (Self::StringLower, [Value::String(text)]) => limited(text.to_lowercase()),
            (Self::CharUpper, [Value::Char(value)]) => {
                Ok(Value::String(value.to_uppercase().collect()))
            }
            (Self::CharLower, [Value::Char(value)]) => {
                Ok(Value::String(value.to_lowercase().collect()))
            }
            (Self::CharIsAscii, [Value::Char(value)]) => Ok(Value::Boolean(value.is_ascii())),
            (Self::CharIsAlphabetic, [Value::Char(value)]) => {
                Ok(Value::Boolean(value.is_alphabetic()))
            }
            (Self::CharIsNumeric, [Value::Char(value)]) => Ok(Value::Boolean(value.is_numeric())),
            (Self::CharIsWhitespace, [Value::Char(value)]) => {
                Ok(Value::Boolean(value.is_whitespace()))
            }
            (Self::CharScalar, [Value::Char(value)]) => Ok(count_value(*value as usize)),
            (
                Self::FormatPad,
                [
                    Value::String(text),
                    Value::Integer {
                        negative,
                        magnitude,
                    },
                    Value::Char(fill),
                    align,
                ],
            ) => {
                let width = if *negative {
                    0
                } else {
                    usize::try_from(*magnitude).unwrap_or(usize::MAX)
                };
                if width > 1_048_576 {
                    return Err(ErrorKind::ValueLimit);
                }
                let align = variant_name(align).ok_or(ErrorKind::Unsupported)?;
                limited(super::format::pad(text, width, *fill, align))
            }
            (
                Self::FormatRadix,
                [
                    Value::Integer {
                        negative,
                        magnitude,
                    },
                    radix,
                    Value::Boolean(prefix),
                    Value::Boolean(sign),
                ],
            ) => {
                let radix = variant_name(radix).ok_or(ErrorKind::Unsupported)?;
                Ok(Value::String(super::format::radix(
                    *negative, *magnitude, radix, *prefix, *sign,
                )))
            }
            (
                Self::FormatFloat32Places,
                [
                    Value::Float(bits),
                    Value::Integer {
                        negative: false,
                        magnitude,
                    },
                ],
            ) => {
                let places = usize::try_from(*magnitude)
                    .map_err(|_| ErrorKind::ValueLimit)?
                    .min(100);
                // Float32 values are held widened.
                #[allow(clippy::cast_possible_truncation)]
                let value = f64::from_bits(*bits) as f32;
                Ok(Value::String(format!("{value:.places$}")))
            }
            (
                Self::FormatFloat64Places,
                [
                    Value::Float(bits),
                    Value::Integer {
                        negative: false,
                        magnitude,
                    },
                ],
            ) => {
                let places = usize::try_from(*magnitude)
                    .map_err(|_| ErrorKind::ValueLimit)?
                    .min(100);
                Ok(Value::String(format!("{:.places$}", f64::from_bits(*bits))))
            }
            (Self::StringIsEmpty, [Value::String(text)]) => Ok(Value::Boolean(text.is_empty())),
            (Self::StringByteCount, [Value::String(text)]) => Ok(count_value(text.len())),
            (Self::StringCharCount, [Value::String(text)]) => Ok(count_value(text.chars().count())),
            (Self::StringContains, [Value::String(text), Value::String(needle)]) => {
                Ok(Value::Boolean(text.contains(needle.as_str())))
            }
            (Self::StringStartsWith, [Value::String(text), Value::String(prefix)]) => {
                Ok(Value::Boolean(text.starts_with(prefix.as_str())))
            }
            (Self::StringEndsWith, [Value::String(text), Value::String(suffix)]) => {
                Ok(Value::Boolean(text.ends_with(suffix.as_str())))
            }
            (Self::MarkdownEscape, [Value::String(text), Value::Boolean(line_start)]) => Ok(
                Value::String(super::format::markdown_escape(text, *line_start)),
            ),
            (Self::EndsLine, [Value::String(text), Value::Boolean(otherwise)]) => {
                Ok(Value::Boolean(if text.is_empty() {
                    *otherwise
                } else {
                    text.ends_with('\n')
                }))
            }
            (Self::IsPositional, [Value::String(name)]) => Ok(Value::Boolean(
                !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()),
            )),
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
            (operation, [left @ Value::Integer { .. }, right @ Value::Integer { .. }])
                if operation.is_int64_binary() =>
            {
                operation.integer_binary(int64(left)?, int64(right)?)
            }
            (operation, [left @ Value::Integer { .. }, right @ Value::Integer { .. }])
                if operation.is_uint64_binary() =>
            {
                operation.uint64_binary(uint64(left)?, uint64(right)?)
            }
            (operation, [left @ Value::Integer { .. }, right @ Value::Integer { .. }])
                if operation.is_uint8_binary() =>
            {
                operation.uint8_binary(uint8(left)?, uint8(right)?)
            }
            (operation, [Value::Float(left), Value::Float(right)])
                if operation.is_float64_binary() =>
            {
                operation.float64_binary(f64::from_bits(*left), f64::from_bits(*right))
            }
            _ => Err(ErrorKind::Unsupported),
        }
    }

    fn is_int64_binary(self) -> bool {
        matches!(
            self,
            Self::AddInt64
                | Self::SubtractInt64
                | Self::MultiplyInt64
                | Self::DivideInt64
                | Self::EqualInt64
                | Self::LessInt64
                | Self::WrappingAddInt64
                | Self::WrappingSubtractInt64
                | Self::WrappingMultiplyInt64
                | Self::CheckedAddInt64
                | Self::CheckedSubtractInt64
                | Self::CheckedMultiplyInt64
        )
    }

    fn is_uint64_binary(self) -> bool {
        matches!(
            self,
            Self::AddUInt64
                | Self::SubtractUInt64
                | Self::MultiplyUInt64
                | Self::DivideUInt64
                | Self::EqualUInt64
                | Self::LessUInt64
        )
    }

    fn is_uint8_binary(self) -> bool {
        matches!(
            self,
            Self::AddUInt8
                | Self::SubtractUInt8
                | Self::MultiplyUInt8
                | Self::DivideUInt8
                | Self::EqualUInt8
                | Self::LessUInt8
        )
    }

    fn is_float64_binary(self) -> bool {
        matches!(
            self,
            Self::AddFloat64
                | Self::SubtractFloat64
                | Self::MultiplyFloat64
                | Self::DivideFloat64
                | Self::EqualFloat64
                | Self::LessFloat64
        )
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
            Self::WrappingAddInt64 => Some(left.wrapping_add(right)),
            Self::WrappingSubtractInt64 => Some(left.wrapping_sub(right)),
            Self::WrappingMultiplyInt64 => Some(left.wrapping_mul(right)),
            Self::CheckedAddInt64 => {
                return Ok(checked_int64(left.checked_add(right)));
            }
            Self::CheckedSubtractInt64 => {
                return Ok(checked_int64(left.checked_sub(right)));
            }
            Self::CheckedMultiplyInt64 => {
                return Ok(checked_int64(left.checked_mul(right)));
            }
            _ => return Err(ErrorKind::Unsupported),
        }
        .ok_or(ErrorKind::Overflow)?;
        Ok(from_i64(value))
    }

    fn uint64_binary(self, left: u64, right: u64) -> Result<Value, ErrorKind> {
        let value = match self {
            Self::AddUInt64 => left.checked_add(right),
            Self::SubtractUInt64 => left.checked_sub(right),
            Self::MultiplyUInt64 => left.checked_mul(right),
            Self::DivideUInt64 if right == 0 => return Err(ErrorKind::DivideByZero),
            Self::DivideUInt64 => left.checked_div(right),
            Self::EqualUInt64 => return Ok(Value::Boolean(left == right)),
            Self::LessUInt64 => return Ok(Value::Boolean(left < right)),
            _ => return Err(ErrorKind::Unsupported),
        }
        .ok_or(ErrorKind::Overflow)?;
        Ok(from_u128(u128::from(value)))
    }

    fn uint8_binary(self, left: u8, right: u8) -> Result<Value, ErrorKind> {
        let value = match self {
            Self::AddUInt8 => left.checked_add(right),
            Self::SubtractUInt8 => left.checked_sub(right),
            Self::MultiplyUInt8 => left.checked_mul(right),
            Self::DivideUInt8 if right == 0 => return Err(ErrorKind::DivideByZero),
            Self::DivideUInt8 => left.checked_div(right),
            Self::EqualUInt8 => return Ok(Value::Boolean(left == right)),
            Self::LessUInt8 => return Ok(Value::Boolean(left < right)),
            _ => return Err(ErrorKind::Unsupported),
        }
        .ok_or(ErrorKind::Overflow)?;
        Ok(from_u128(u128::from(value)))
    }

    fn float64_binary(self, left: f64, right: f64) -> Result<Value, ErrorKind> {
        match self {
            Self::AddFloat64 => Ok(Value::Float((left + right).to_bits())),
            Self::SubtractFloat64 => Ok(Value::Float((left - right).to_bits())),
            Self::MultiplyFloat64 => Ok(Value::Float((left * right).to_bits())),
            Self::DivideFloat64 => Ok(Value::Float((left / right).to_bits())),
            Self::EqualFloat64 => Ok(Value::Boolean(left == right)),
            Self::LessFloat64 => Ok(Value::Boolean(left < right)),
            _ => Err(ErrorKind::Unsupported),
        }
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

fn uint64(value: &Value) -> Result<u64, ErrorKind> {
    let Value::Integer {
        negative,
        magnitude,
    } = *value
    else {
        return Err(ErrorKind::Unsupported);
    };
    if negative && magnitude != 0 {
        return Err(ErrorKind::Overflow);
    }
    u64::try_from(magnitude).ok().ok_or(ErrorKind::Overflow)
}

fn uint8(value: &Value) -> Result<u8, ErrorKind> {
    let Value::Integer {
        negative,
        magnitude,
    } = *value
    else {
        return Err(ErrorKind::Unsupported);
    };
    if negative && magnitude != 0 {
        return Err(ErrorKind::Overflow);
    }
    u8::try_from(magnitude).ok().ok_or(ErrorKind::Overflow)
}

fn from_i64(value: i64) -> Value {
    Value::Integer {
        negative: value < 0,
        magnitude: value.unsigned_abs().into(),
    }
}

fn from_u128(magnitude: u128) -> Value {
    Value::Integer {
        negative: false,
        magnitude,
    }
}

fn checked_int64(value: Option<i64>) -> Value {
    match value {
        Some(value) => Value::Variant {
            name: Name::new("Some"),
            arguments: vec![(None, from_i64(value))],
        },
        None => Value::Variant {
            name: Name::new("None"),
            arguments: Vec::new(),
        },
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

/// Hexadecimal byte pairs, optionally separated by single spaces between pairs.
/// A string result, held to the 1 MiB value limit.
fn limited(text: String) -> Result<Value, ErrorKind> {
    if text.len() > 1_048_576 {
        Err(ErrorKind::ValueLimit)
    } else {
        Ok(Value::String(text))
    }
}

/// The variant name of an enum value such as `.Hex`.
fn variant_name(value: &Value) -> Option<&str> {
    match value {
        Value::Variant { name, .. } | Value::TypedVariant { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

/// A non-negative count as an `Int` value.
fn count_value(count: usize) -> Value {
    Value::Integer {
        negative: false,
        magnitude: u128::try_from(count).unwrap_or(u128::MAX),
    }
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let mut rest = text.as_bytes();
    while !rest.is_empty() {
        if !bytes.is_empty() && rest[0] == b' ' {
            // A run of spaces separates pairs; it cannot end the text.
            let spaces = rest.iter().take_while(|byte| **byte == b' ').count();
            rest = &rest[spaces..];
        }
        let [high, low, tail @ ..] = rest else {
            return None;
        };
        let high = char::from(*high).to_digit(16)?;
        let low = char::from(*low).to_digit(16)?;
        bytes.push(u8::try_from(high * 16 + low).ok()?);
        rest = tail;
    }
    Some(bytes)
}

/// Standard base64 with padding (RFC 4648, section 4).
fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    fn digit(byte: u8) -> Option<u32> {
        Some(u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    }
    let input = text.as_bytes();
    if !input.len().is_multiple_of(4) {
        return None;
    }
    let mut bytes = Vec::with_capacity(input.len() / 4 * 3);
    let (chunks, _) = input.as_chunks::<4>();
    let last = chunks.len().saturating_sub(1);
    for (index, chunk) in chunks.iter().enumerate() {
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if padding > 2 || (padding > 0 && index != last) {
            return None;
        }
        let mut group = 0u32;
        for &byte in &chunk[..4 - padding] {
            group = group << 6 | digit(byte)?;
        }
        group <<= 6 * padding;
        let [_, first, second, third] = group.to_be_bytes();
        let decoded = [first, second, third];
        let kept = 3 - padding;
        // Canonical form: bits dropped by padding must be zero.
        if decoded[kept..].iter().any(|byte| *byte != 0) {
            return None;
        }
        bytes.extend_from_slice(&decoded[..kept]);
    }
    Some(bytes)
}

#[cfg(test)]
mod text_tests {
    use super::{base64_bytes, hex_bytes};

    #[test]
    fn hex_pairs() {
        assert_eq!(hex_bytes("7f 45 4c 46"), Some(vec![0x7f, 0x45, 0x4c, 0x46]));
        assert_eq!(hex_bytes("7f454C46"), Some(vec![0x7f, 0x45, 0x4c, 0x46]));
        assert_eq!(hex_bytes(""), Some(Vec::new()));
        assert_eq!(hex_bytes("7f   45"), Some(vec![0x7f, 0x45]));
        assert_eq!(hex_bytes("7f 45 "), None);
        assert_eq!(hex_bytes(" 7f"), None);
        assert_eq!(hex_bytes("7f\n45"), None);
        assert_eq!(hex_bytes("7g"), None);
        assert_eq!(hex_bytes("7"), None);
        assert_eq!(hex_bytes(" 7f"), None);
    }

    #[test]
    fn base64_padded() {
        assert_eq!(base64_bytes("TWFu"), Some(b"Man".to_vec()));
        assert_eq!(base64_bytes("TWE="), Some(b"Ma".to_vec()));
        assert_eq!(base64_bytes("TQ=="), Some(b"M".to_vec()));
        assert_eq!(base64_bytes(""), Some(Vec::new()));
        assert_eq!(base64_bytes("TQ"), None);
        assert_eq!(base64_bytes("TR=="), None);
        assert_eq!(base64_bytes("TQ==TWFu"), None);
    }
}
