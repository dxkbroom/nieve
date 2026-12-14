//! Text forms of values: the `Display` and `Debug` rules of the bundled `nv::text` module.
//!
//! Everything here is deterministic: no locale, time zone or host input.

use std::fmt::{Display, LowerExp, Write};

use super::Value;

/// Decimal text of an integer, with `-` for negatives.
pub(crate) fn integer(negative: bool, magnitude: u128) -> String {
    if negative && magnitude != 0 {
        format!("-{magnitude}")
    } else {
        magnitude.to_string()
    }
}

/// `Float64` text: the shortest decimal that reads back as the same value, in plain notation for
/// magnitudes from `1e-6` up to but not including `1e21` and exponent form outside, the
/// thresholds of ECMAScript's number-to-string. `debug` keeps `.0` on whole plain values.
pub(crate) fn float64(value: f64, debug: bool) -> String {
    float(
        value,
        value.is_nan(),
        value.is_infinite(),
        value == 0.0,
        value.is_sign_negative(),
        debug,
    )
}

/// `Float32` text, with the same rules as [`float64`] and the shortest digits of a `Float32`.
pub(crate) fn float32(value: f32, debug: bool) -> String {
    float(
        value,
        value.is_nan(),
        value.is_infinite(),
        value == 0.0,
        value.is_sign_negative(),
        debug,
    )
}

fn float<F: Display + LowerExp>(
    value: F,
    nan: bool,
    infinite: bool,
    zero: bool,
    negative: bool,
    debug: bool,
) -> String {
    if nan {
        return "NaN".into();
    }
    let sign = if negative { "-" } else { "" };
    if infinite {
        return format!("{sign}inf");
    }
    if zero {
        return format!("{sign}0{}", if debug { ".0" } else { "" });
    }
    // `{:e}` gives the shortest round-trip digits: `d.ddde<exp>`.
    let scientific = format!("{value:e}");
    let scientific = scientific.trim_start_matches('-');
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let count = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    // ECMAScript's n: the position of the decimal point relative to the digits.
    let point = exponent + 1;
    let mut text = String::from(sign);
    if count <= point && point <= 21 {
        text.push_str(&digits);
        text.extend(std::iter::repeat_n(
            '0',
            usize::try_from(point - count).unwrap_or(0),
        ));
        if debug {
            text.push_str(".0");
        }
    } else if 0 < point && point <= 21 {
        let split = usize::try_from(point).unwrap_or(0);
        text.push_str(&digits[..split]);
        text.push('.');
        text.push_str(&digits[split..]);
    } else if -6 < point && point <= 0 {
        text.push_str("0.");
        text.extend(std::iter::repeat_n(
            '0',
            usize::try_from(-point).unwrap_or(0),
        ));
        text.push_str(&digits);
    } else {
        text.push_str(&digits[..1]);
        if digits.len() > 1 {
            text.push('.');
            text.push_str(&digits[1..]);
        }
        let _ = write!(text, "e{}", point - 1);
    }
    text
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn push_escaped(text: &mut String, c: char, delimiter: char) {
    match c {
        '\\' => text.push_str("\\\\"),
        '\n' => text.push_str("\\n"),
        '\r' => text.push_str("\\r"),
        '\t' => text.push_str("\\t"),
        '\0' => text.push_str("\\0"),
        c if c == delimiter => {
            text.push('\\');
            text.push(c);
        }
        c if c.is_control() || is_bidi_control(c) => {
            let _ = write!(text, "\\u{{{:x}}}", u32::from(c));
        }
        c => text.push(c),
    }
}

/// A string as a literal, with the strict escape list: control characters and bidirectional
/// marks are written as `\u{...}`.
pub(crate) fn quote_string(value: &str) -> String {
    let mut text = String::with_capacity(value.len() + 2);
    text.push('"');
    for c in value.chars() {
        push_escaped(&mut text, c, '"');
    }
    text.push('"');
    text
}

/// A char as a literal. A char literal escapes only its own delimiter, `'`.
pub(crate) fn quote_char(value: char) -> String {
    let mut text = String::from("'");
    push_escaped(&mut text, value, '\'');
    text.push('\'');
    text
}

/// A byte string as a literal: printable ASCII as is, everything else as `\xHH`.
pub(crate) fn quote_bytes(value: &[u8]) -> String {
    let mut text = String::with_capacity(value.len() + 3);
    text.push_str("b\"");
    for &byte in value {
        match byte {
            b'\\' => text.push_str("\\\\"),
            b'"' => text.push_str("\\\""),
            b'\n' => text.push_str("\\n"),
            b'\r' => text.push_str("\\r"),
            b'\t' => text.push_str("\\t"),
            0 => text.push_str("\\0"),
            0x20..=0x7e => text.push(char::from(byte)),
            _ => {
                let _ = write!(text, "\\x{byte:02x}");
            }
        }
    }
    text.push('"');
    text
}

/// Pad `text` to `width` graphemes with `fill`; a longer text is never truncated.
pub(super) fn pad(text: &str, width: usize, fill: char, align: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let length = text.graphemes(true).count();
    let missing = width.saturating_sub(length);
    let (before, after) = match align {
        "Left" => (0, missing),
        "Center" => (missing / 2, missing - missing / 2),
        _ => (missing, 0),
    };
    let mut out = String::with_capacity(text.len() + missing * fill.len_utf8());
    out.extend(std::iter::repeat_n(fill, before));
    out.push_str(text);
    out.extend(std::iter::repeat_n(fill, after));
    out
}

/// An integer in `radix` (a `Radix` variant name), with an optional base prefix and sign.
pub(super) fn radix(
    negative: bool,
    magnitude: u128,
    radix: &str,
    prefix: bool,
    sign: bool,
) -> String {
    let (marker, digits) = match radix {
        "Binary" => ("0b", format!("{magnitude:b}")),
        "Octal" => ("0o", format!("{magnitude:o}")),
        "Hex" => ("0x", format!("{magnitude:x}")),
        "HexUpper" => ("0x", format!("{magnitude:X}")),
        _ => ("", magnitude.to_string()),
    };
    let sign = if negative {
        "-"
    } else if sign {
        "+"
    } else {
        ""
    };
    format!("{sign}{}{digits}", if prefix { marker } else { "" })
}

/// Approximate `Debug` text for a runtime value, matching the bundled `nv::text` forms for the
/// shapes used by compile-time evaluation. `pretty` writes one field or element per line.
pub(crate) fn debug_value(value: &Value, pretty: bool) -> String {
    debug_value_inner(value, pretty, 0)
}

fn debug_value_inner(value: &Value, pretty: bool, depth: usize) -> String {
    match value {
        Value::Integer {
            negative,
            magnitude,
        } => integer(*negative, *magnitude),
        Value::Float(bits) => float64(f64::from_bits(*bits), true),
        Value::Boolean(value) => {
            if *value {
                "true".into()
            } else {
                "false".into()
            }
        }
        Value::Unit => "()".into(),
        Value::String(text) | Value::TextLiteral(text) => quote_string(text),
        Value::Char(value) => quote_char(*value),
        Value::Bytes(bytes) => quote_bytes(bytes),
        Value::List(items) => format_sequence("", '[', ']', items.iter(), pretty, depth, |item| {
            debug_value_inner(item, pretty, depth + 1)
        }),
        Value::Map(entries) => {
            if entries.is_empty() {
                return "[:]".into();
            }
            format_sequence(
                "",
                '[',
                ']',
                entries.iter(),
                pretty,
                depth,
                |(key, value)| {
                    format!(
                        "{}: {}",
                        debug_value_inner(key, pretty, depth + 1),
                        debug_value_inner(value, pretty, depth + 1)
                    )
                },
            )
        }
        Value::Variant { name, arguments }
        | Value::TypedVariant {
            name, arguments, ..
        } => format_call(name.as_str(), arguments.as_slice(), pretty, depth),
        Value::Record { owner, fields } => {
            let arguments: Vec<_> = fields
                .iter()
                .map(|(name, value)| (Some(*name), value.clone()))
                .collect();
            format_call(owner.name.as_str(), &arguments, pretty, depth)
        }
        other => format!("{other:?}"),
    }
}

fn format_call(
    name: &str,
    arguments: &[(Option<nieve_base::Name>, Value)],
    pretty: bool,
    depth: usize,
) -> String {
    if arguments.is_empty() {
        return name.to_owned();
    }
    format_sequence(
        name,
        '(',
        ')',
        arguments.iter(),
        pretty,
        depth,
        |(label, value)| match label {
            Some(label) if !label.as_str().bytes().all(|byte| byte.is_ascii_digit()) => {
                format!(
                    "{}: {}",
                    label.as_str(),
                    debug_value_inner(value, pretty, depth + 1)
                )
            }
            _ => debug_value_inner(value, pretty, depth + 1),
        },
    )
}

fn format_sequence<'a, T: 'a>(
    prefix: &str,
    open: char,
    close: char,
    items: impl ExactSizeIterator<Item = T>,
    pretty: bool,
    depth: usize,
    mut render: impl FnMut(T) -> String,
) -> String {
    let count = items.len();
    let mut out = String::new();
    out.push_str(prefix);
    out.push(open);
    if count == 0 {
        out.push(close);
        return out;
    }
    if pretty {
        for item in items {
            out.push('\n');
            indent(&mut out, depth + 1);
            out.push_str(&render(item));
            out.push(',');
        }
        out.push('\n');
        indent(&mut out, depth);
        out.push(close);
    } else {
        let mut first = true;
        for item in items {
            if !first {
                out.push_str(", ");
            }
            first = false;
            out.push_str(&render(item));
        }
        out.push(close);
    }
    out
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("    ");
    }
}

/// Whether equality failure output should use a multi-line diff.
pub(crate) fn wants_line_diff(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::String(left), Value::String(right))
        | (Value::TextLiteral(left), Value::TextLiteral(right))
        | (Value::String(left), Value::TextLiteral(right))
        | (Value::TextLiteral(left), Value::String(right)) => {
            left.contains('\n') || right.contains('\n') || left.len() > 40 || right.len() > 40
        }
        (Value::List(_), Value::List(_)) | (Value::Map(_), Value::Map(_)) => true,
        (
            Value::Record { .. } | Value::Variant { .. } | Value::TypedVariant { .. },
            Value::Record { .. } | Value::Variant { .. } | Value::TypedVariant { .. },
        ) => true,
        _ => false,
    }
}

/// Vitest-style `- Expected` / `+ Received` line diff of two Debug forms.
pub(crate) fn equality_diff(actual: &Value, expected: &Value) -> String {
    let pretty = wants_line_diff(actual, expected);
    let received = match (actual, pretty) {
        (Value::String(text) | Value::TextLiteral(text), true)
            if text.contains('\n') || text.len() > 40 =>
        {
            text.clone()
        }
        _ => debug_value(actual, pretty),
    };
    let expected_text = match (expected, pretty) {
        (Value::String(text) | Value::TextLiteral(text), true)
            if text.contains('\n') || text.len() > 40 =>
        {
            text.clone()
        }
        _ => debug_value(expected, pretty),
    };
    let mut lines = vec!["- Expected".into(), "+ Received".into(), String::new()];
    lines.extend(line_diff(&expected_text, &received));
    lines.join("\n")
}

/// Line-oriented diff: shared lines are indented, removals prefixed with `- `, additions with `+ `.
pub(crate) fn line_diff(expected: &str, received: &str) -> Vec<String> {
    let left: Vec<&str> = expected.lines().collect();
    let right: Vec<&str> = received.lines().collect();
    if left.is_empty() && right.is_empty() {
        return Vec::new();
    }
    let (table, _) = lcs_table(&left, &right);
    let mut out = Vec::new();
    walk_lcs(&table, &left, &right, left.len(), right.len(), &mut out);
    out
}

fn lcs_table(left: &[&str], right: &[&str]) -> (Vec<Vec<usize>>, usize) {
    let mut table = vec![vec![0; right.len() + 1]; left.len() + 1];
    for i in 1..=left.len() {
        for j in 1..=right.len() {
            table[i][j] = if left[i - 1] == right[j - 1] {
                table[i - 1][j - 1] + 1
            } else {
                table[i - 1][j].max(table[i][j - 1])
            };
        }
    }
    let length = table[left.len()][right.len()];
    (table, length)
}

fn walk_lcs(
    table: &[Vec<usize>],
    left: &[&str],
    right: &[&str],
    i: usize,
    j: usize,
    out: &mut Vec<String>,
) {
    if i > 0 && j > 0 && left[i - 1] == right[j - 1] {
        walk_lcs(table, left, right, i - 1, j - 1, out);
        out.push(format!("  {}", left[i - 1]));
    } else if j > 0 && (i == 0 || table[i][j - 1] >= table[i - 1][j]) {
        walk_lcs(table, left, right, i, j - 1, out);
        out.push(format!("+ {}", right[j - 1]));
    } else if i > 0 {
        walk_lcs(table, left, right, i - 1, j, out);
        out.push(format!("- {}", left[i - 1]));
    }
}

/// Escape `text` for Markdown: a backslash before `\`, a backtick, `*`, `_`, `[`, `]`, `<`, `>`,
/// `&`, `~` and `|` anywhere, and before a leading `#`, `-`, `+` or the dot of `digits.` at the
/// start of a line. `line_start` says whether `text` begins a line.
pub(super) fn markdown_escape(text: &str, line_start: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let mut rest = line;
        if index > 0 || line_start {
            let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
            out.push_str(&line[..indent]);
            rest = &line[indent..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if rest.starts_with(['#', '-', '+']) {
                out.push('\\');
            } else if digits > 0 && rest[digits..].starts_with('.') {
                out.push_str(&rest[..digits]);
                out.push('\\');
                rest = &rest[digits..];
            }
        }
        for ch in rest.chars() {
            if matches!(
                ch,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~' | '|'
            ) {
                out.push('\\');
            }
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_follow_the_ecmascript_thresholds() {
        let cases = [
            (1.0, "1", "1.0"),
            (0.1, "0.1", "0.1"),
            (19.99, "19.99", "19.99"),
            (1e21, "1e21", "1e21"),
            (1e20, "100000000000000000000", "100000000000000000000.0"),
            (1.5e-8, "1.5e-8", "1.5e-8"),
            (0.000_001, "0.000001", "0.000001"),
            (1e-7, "1e-7", "1e-7"),
            (-2.5, "-2.5", "-2.5"),
            (-0.0, "-0", "-0.0"),
            (0.0, "0", "0.0"),
            (f64::NAN, "NaN", "NaN"),
            (f64::INFINITY, "inf", "inf"),
            (f64::NEG_INFINITY, "-inf", "-inf"),
            (123_456.789, "123456.789", "123456.789"),
        ];
        for (value, display, debug) in cases {
            assert_eq!(float64(value, false), display, "{value}");
            assert_eq!(float64(value, true), debug, "{value}");
        }
        assert_eq!(float32(0.1, false), "0.1");
        assert_eq!(float32(16_777_216.0, true), "16777216.0");
    }

    #[test]
    fn integers() {
        assert_eq!(integer(false, 42), "42");
        assert_eq!(integer(true, 7), "-7");
        assert_eq!(integer(true, 0), "0");
        assert_eq!(integer(false, u128::MAX), u128::MAX.to_string());
    }

    #[test]
    fn literals_escape_strictly() {
        assert_eq!(quote_string("a\nb"), "\"a\\nb\"");
        assert_eq!(
            quote_string("say \"hi\" \\ 'x'"),
            "\"say \\\"hi\\\" \\\\ 'x'\""
        );
        assert_eq!(quote_string("\u{202e}\u{7}"), "\"\\u{202e}\\u{7}\"");
        assert_eq!(quote_string("caf\u{e9}"), "\"caf\u{e9}\"");
        assert_eq!(quote_char('a'), "'a'");
        assert_eq!(quote_char('\''), "'\\''");
        assert_eq!(quote_char('"'), "'\"'");
        assert_eq!(quote_bytes(b"\x7fELF"), "b\"\\x7fELF\"");
        assert_eq!(quote_bytes(b"a\"\n"), "b\"a\\\"\\n\"");
    }

    #[test]
    fn markdown_escapes_inline_and_line_start_markers() {
        assert_eq!(markdown_escape("a*b_c", false), "a\\*b\\_c");
        assert_eq!(markdown_escape("# x", true), "\\# x");
        assert_eq!(markdown_escape("# x", false), "# x");
        assert_eq!(markdown_escape("1. a\n- b", false), "1. a\n\\- b");
        assert_eq!(markdown_escape("12. a", true), "12\\. a");
        assert_eq!(markdown_escape("`x` <b>", false), "\\`x\\` \\<b\\>");
    }

    #[test]
    fn pads_by_graphemes_and_formats_radixes() {
        assert_eq!(pad("8080", 6, '0', "Right"), "008080");
        assert_eq!(pad("ab", 5, '*', "Center"), "*ab**");
        assert_eq!(pad("e\u{301}", 3, '.', "Left"), "e\u{301}..");
        assert_eq!(pad("long", 2, ' ', "Right"), "long");
        assert_eq!(radix(false, 255, "Hex", true, false), "0xff");
        assert_eq!(radix(true, 5, "Binary", false, false), "-101");
        assert_eq!(radix(false, 7, "Decimal", false, true), "+7");
    }

    #[test]
    fn equality_line_diff_marks_changed_lines() {
        let diff = line_diff("one\ntwo\nthree", "one\ntoo\nthree");
        assert_eq!(
            diff,
            vec![
                "  one".to_owned(),
                "- two".to_owned(),
                "+ too".to_owned(),
                "  three".to_owned(),
            ]
        );
        let list_diff = equality_diff(
            &Value::List(vec![
                Value::Integer {
                    negative: false,
                    magnitude: 1,
                },
                Value::Integer {
                    negative: false,
                    magnitude: 2,
                },
            ]),
            &Value::List(vec![
                Value::Integer {
                    negative: false,
                    magnitude: 1,
                },
                Value::Integer {
                    negative: false,
                    magnitude: 9,
                },
            ]),
        );
        assert!(list_diff.contains("- Expected"), "{list_diff}");
        assert!(list_diff.contains("+ Received"), "{list_diff}");
        assert!(list_diff.contains("-     9,"), "{list_diff}");
        assert!(list_diff.contains("+     2,"), "{list_diff}");
    }
}
