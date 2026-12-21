//! Deterministic value intrinsics executed by the shared VM.

use nieve_ir::execution::{RunError, RunValue as Value};
use nieve_ir::intrinsic::{Intrinsic, IntrinsicImplementation};

pub(crate) fn is_value_intrinsic(hook: &str) -> bool {
    Intrinsic::lookup(hook)
        .is_some_and(|intrinsic| intrinsic.implementation() == IntrinsicImplementation::Value)
}

pub(crate) fn execute(hook: &str, arguments: &[Value]) -> Result<Value, RunError> {
    let invalid = || RunError::Failed(format!("invalid arguments to `{hook}`"));
    let intrinsic = Intrinsic::lookup(hook).ok_or_else(invalid)?;
    match (intrinsic, arguments) {
        (Intrinsic::Not, [Value::Bool(value)]) => Ok(Value::Bool(!value)),
        (Intrinsic::GraphemeIsSingle, [Value::String(text)]) => {
            use unicode_segmentation::UnicodeSegmentation;
            Ok(Value::Bool(text.graphemes(true).count() == 1))
        }
        // A grapheme is held as its text; the type keeps it apart from `String`.
        (Intrinsic::GraphemeOf | Intrinsic::GraphemeString, [Value::String(text)]) => {
            Ok(Value::String(text.clone()))
        }
        (Intrinsic::BytesIsHex, [Value::String(text)]) => {
            Ok(Value::Bool(hex_bytes(text).is_some()))
        }
        (Intrinsic::BytesFromHex, [Value::String(text)]) => hex_bytes(text)
            .map(Value::Bytes)
            .ok_or(RunError::Failed("MalformedText".into())),
        (Intrinsic::BytesIsBase64, [Value::String(text)]) => {
            Ok(Value::Bool(base64_bytes(text).is_some()))
        }
        (Intrinsic::BytesFromBase64, [Value::String(text)]) => base64_bytes(text)
            .map(Value::Bytes)
            .ok_or(RunError::Failed("MalformedText".into())),
        (Intrinsic::FormatInteger, [value]) => {
            let (negative, magnitude) = integer_parts(value).ok_or_else(invalid)?;
            Ok(Value::String(crate::format::integer(negative, magnitude)))
        }
        (Intrinsic::FormatFloat32, [Value::Float(bits), Value::Bool(debug)]) => {
            let value = *bits;
            // Float32 values are held widened; print the shortest text that reads back as
            // the same Float32.
            #[allow(clippy::cast_possible_truncation)]
            let narrow = value as f32;
            Ok(Value::String(crate::format::float32(narrow, *debug)))
        }
        (Intrinsic::FormatFloat64, [Value::Float(bits), Value::Bool(debug)]) => {
            Ok(Value::String(crate::format::float64(*bits, *debug)))
        }
        (Intrinsic::QuoteString, [Value::String(text)]) => {
            Ok(Value::String(crate::format::quote_string(text)))
        }
        (Intrinsic::QuoteChar, [Value::Char(value)]) => {
            Ok(Value::String(crate::format::quote_char(*value)))
        }
        (Intrinsic::QuoteBytes, [Value::Bytes(bytes)]) => {
            Ok(Value::String(crate::format::quote_bytes(bytes)))
        }
        (Intrinsic::BuilderNew, [..]) => Ok(Value::String(String::new())),
        (Intrinsic::BuilderAppend, [Value::String(built), Value::String(text)]) => {
            limited(format!("{built}{text}"))
        }
        (Intrinsic::BuilderAppendChar, [Value::String(built), Value::Char(value)]) => {
            limited(format!("{built}{value}"))
        }
        (Intrinsic::BuilderByteCount, [Value::String(built)]) => Ok(count_value(built.len())),
        (Intrinsic::BuilderIsEmpty, [Value::String(built)]) => Ok(Value::Bool(built.is_empty())),
        (Intrinsic::BuilderClear, [Value::String(_)]) => Ok(Value::String(String::new())),
        (Intrinsic::BuilderBuild, [Value::String(built)]) => Ok(Value::String(built.clone())),
        (Intrinsic::StringGraphemeCount, [Value::String(text)]) => {
            use unicode_segmentation::UnicodeSegmentation;
            Ok(count_value(text.graphemes(true).count()))
        }
        (Intrinsic::StringLines, [Value::String(text)]) => Ok(Value::List(
            text.lines()
                .map(|line| Value::String(line.to_owned()))
                .collect(),
        )),
        (Intrinsic::StringSplit, [Value::String(text), Value::String(separator)]) => {
            Ok(Value::List(if separator.is_empty() {
                vec![Value::String(text.clone())]
            } else {
                text.split(separator.as_str())
                    .map(|part| Value::String(part.to_owned()))
                    .collect()
            }))
        }
        (Intrinsic::StringTrim, [Value::String(text)]) => Ok(Value::String(text.trim().to_owned())),
        (
            Intrinsic::StringReplace,
            [Value::String(text), Value::String(from), Value::String(to)],
        ) => {
            let occurrences = text.match_indices(from.as_str()).count();
            let size = occurrences
                .checked_mul(to.len())
                .and_then(|added| (text.len() - occurrences * from.len()).checked_add(added))
                .filter(|size| *size <= 1_048_576)
                .ok_or(RunError::Limit("value size"))?;
            let mut result = String::with_capacity(size);
            let mut end = 0;
            for (start, matched) in text.match_indices(from.as_str()) {
                result.push_str(&text[end..start]);
                result.push_str(to);
                end = start + matched.len();
            }
            result.push_str(&text[end..]);
            Ok(Value::String(result))
        }
        (Intrinsic::StringUpper, [Value::String(text)]) => limited(text.to_uppercase()),
        (Intrinsic::StringLower, [Value::String(text)]) => limited(text.to_lowercase()),
        (Intrinsic::CharUpper, [Value::Char(value)]) => {
            Ok(Value::String(value.to_uppercase().collect()))
        }
        (Intrinsic::CharLower, [Value::Char(value)]) => {
            Ok(Value::String(value.to_lowercase().collect()))
        }
        (Intrinsic::CharIsAscii, [Value::Char(value)]) => Ok(Value::Bool(value.is_ascii())),
        (Intrinsic::CharIsAlphabetic, [Value::Char(value)]) => {
            Ok(Value::Bool(value.is_alphabetic()))
        }
        (Intrinsic::CharIsNumeric, [Value::Char(value)]) => Ok(Value::Bool(value.is_numeric())),
        (Intrinsic::CharIsWhitespace, [Value::Char(value)]) => {
            Ok(Value::Bool(value.is_whitespace()))
        }
        (Intrinsic::CharScalar, [Value::Char(value)]) => Ok(count_value(*value as usize)),
        (Intrinsic::FormatPad, [Value::String(text), number, Value::Char(fill), align]) => {
            let (negative, magnitude) = integer_parts(number).ok_or_else(invalid)?;
            let width = if negative {
                0
            } else {
                usize::try_from(magnitude).unwrap_or(usize::MAX)
            };
            if width > 1_048_576 {
                return Err(RunError::Limit("value size"));
            }
            let align = variant_name(align).ok_or_else(invalid)?;
            limited(crate::format::pad(text, width, *fill, align))
        }
        (Intrinsic::FormatRadix, [number, radix, Value::Bool(prefix), Value::Bool(sign)]) => {
            let (negative, magnitude) = integer_parts(number).ok_or_else(invalid)?;
            let radix = variant_name(radix).ok_or_else(invalid)?;
            Ok(Value::String(crate::format::radix(
                negative, magnitude, radix, *prefix, *sign,
            )))
        }
        (Intrinsic::FormatFloat32Places, [Value::Float(bits), number]) => {
            let (_, magnitude) = integer_parts(number)
                .filter(|(negative, _)| !negative)
                .ok_or_else(invalid)?;
            let places = usize::try_from(magnitude)
                .map_err(|_| RunError::Limit("value size"))?
                .min(100);
            // Float32 values are held widened.
            #[allow(clippy::cast_possible_truncation)]
            let value = *bits as f32;
            Ok(Value::String(format!("{value:.places$}")))
        }
        (Intrinsic::FormatFloat64Places, [Value::Float(bits), number]) => {
            let (_, magnitude) = integer_parts(number)
                .filter(|(negative, _)| !negative)
                .ok_or_else(invalid)?;
            let places = usize::try_from(magnitude)
                .map_err(|_| RunError::Limit("value size"))?
                .min(100);
            Ok(Value::String(format!("{:.places$}", *bits)))
        }
        (Intrinsic::StringIsEmpty, [Value::String(text)]) => Ok(Value::Bool(text.is_empty())),
        (Intrinsic::StringByteCount, [Value::String(text)]) => Ok(count_value(text.len())),
        (Intrinsic::StringCharCount, [Value::String(text)]) => {
            Ok(count_value(text.chars().count()))
        }
        (Intrinsic::StringContains, [Value::String(text), Value::String(needle)]) => {
            Ok(Value::Bool(text.contains(needle.as_str())))
        }
        (Intrinsic::StringStartsWith, [Value::String(text), Value::String(prefix)]) => {
            Ok(Value::Bool(text.starts_with(prefix.as_str())))
        }
        (Intrinsic::StringEndsWith, [Value::String(text), Value::String(suffix)]) => {
            Ok(Value::Bool(text.ends_with(suffix.as_str())))
        }
        (Intrinsic::MarkdownEscape, [Value::String(text), Value::Bool(line_start)]) => Ok(
            Value::String(crate::format::markdown_escape(text, *line_start)),
        ),
        (Intrinsic::EndsLine, [Value::String(text), Value::Bool(otherwise)]) => {
            Ok(Value::Bool(if text.is_empty() {
                *otherwise
            } else {
                text.ends_with('\n')
            }))
        }
        (Intrinsic::IsPositional, [Value::String(name)]) => Ok(Value::Bool(
            !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()),
        )),
        (Intrinsic::EqualBool, [Value::Bool(left), Value::Bool(right)]) => {
            Ok(Value::Bool(left == right))
        }
        (Intrinsic::EqualString, [Value::String(left), Value::String(right)]) => {
            Ok(Value::Bool(left == right))
        }
        (Intrinsic::LessString, [Value::String(left), Value::String(right)]) => {
            Ok(Value::Bool(left < right))
        }
        (Intrinsic::Concatenate, [Value::String(left), Value::String(right)]) => {
            let size = left.len().saturating_add(right.len());
            if size > 1_048_576 {
                return Err(RunError::Limit("value size"));
            }
            let mut value = String::with_capacity(size);
            value.push_str(left);
            value.push_str(right);
            Ok(Value::String(value))
        }
        _ => Err(invalid()),
    }
}

fn integer_parts(value: &Value) -> Option<(bool, u128)> {
    match value {
        Value::Int(value) => Some((value.is_negative(), u128::from(value.unsigned_abs()))),
        Value::UInt(value) => Some((false, u128::from(*value))),
        _ => None,
    }
}

/// A string result, held to the 1 MiB value limit.
fn limited(text: String) -> Result<Value, RunError> {
    if text.len() > 1_048_576 {
        Err(RunError::Limit("value size"))
    } else {
        Ok(Value::String(text))
    }
}

/// The variant name of an enum value such as `.Hex`.
fn variant_name(value: &Value) -> Option<&str> {
    match value {
        Value::Variant { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

/// A non-negative count as an `Int` value.
fn count_value(count: usize) -> Value {
    Value::Int(i64::try_from(count).expect("value length fits in Int"))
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
    use super::{RunError, Value, base64_bytes, execute, hex_bytes};

    #[test]
    fn replacement_checks_size_before_building_output() {
        let args = [
            Value::String("éé".into()),
            Value::String("é".into()),
            Value::String("x".repeat(600_000)),
        ];
        assert_eq!(
            execute("string.replace", &args),
            Err(RunError::Limit("value size"))
        );
    }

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
