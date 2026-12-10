fn integer_parts(digits: &str) -> (bool, u32, &str) {
    let unsigned = digits.strip_prefix('-').unwrap_or(digits);
    let (radix, magnitude) = match unsigned.as_bytes().get(..2) {
        Some(b"0x" | b"0X") => (16, &unsigned[2..]),
        Some(b"0b" | b"0B") => (2, &unsigned[2..]),
        Some(b"0o" | b"0O") => (8, &unsigned[2..]),
        _ => (10, unsigned),
    };
    (digits.starts_with('-'), radix, magnitude)
}

pub(crate) fn integer_token(source: &str) -> Option<(bool, u128)> {
    let digits = without_separators(source);
    let (negative, radix, value) = integer_parts(&digits);
    Some((negative, u128::from_str_radix(value, radix).ok()?))
}

pub(super) fn integer_value(source: &str) -> Option<(bool, u128)> {
    let (negative, magnitude) = integer_token(source)?;
    Some((negative && magnitude != 0, magnitude))
}

pub(crate) fn without_separators(source: &str) -> std::borrow::Cow<'_, str> {
    if source.contains('_') {
        std::borrow::Cow::Owned(source.replace('_', ""))
    } else {
        std::borrow::Cow::Borrowed(source)
    }
}

pub(crate) fn is_decimal(source: &str) -> bool {
    integer_parts(source).1 == 10
}

/// The kind of a literal token, read from its prefix and delimiters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralForm {
    /// `"..."`
    Plain,
    /// `"""` ... `"""`
    Multiline,
    /// `r"..."`, `r#"..."#`, and their multiline forms, with the hash count.
    Raw { hashes: usize, multiline: bool },
    /// `'c'`
    Char,
    /// `b'c'`
    Byte,
    /// `b"..."`
    Bytes,
    /// `br"..."` and `br#"..."#`
    RawBytes { hashes: usize },
}

impl LiteralForm {
    pub(crate) fn of(source: &str) -> Option<Self> {
        let raw = |rest: &str| {
            let hashes = rest.len() - rest.trim_start_matches('#').len();
            rest[hashes..].starts_with('"').then_some(hashes)
        };
        Some(if source.starts_with("\"\"\"") {
            Self::Multiline
        } else if source.starts_with('"') {
            Self::Plain
        } else if source.starts_with('\'') {
            Self::Char
        } else if source.starts_with("b'") {
            Self::Byte
        } else if source.starts_with("b\"") {
            Self::Bytes
        } else if let Some(rest) = source.strip_prefix("br") {
            Self::RawBytes { hashes: raw(rest)? }
        } else {
            let rest = source.strip_prefix('r')?;
            let hashes = raw(rest)?;
            Self::Raw {
                hashes,
                multiline: rest[hashes..].starts_with("\"\"\""),
            }
        })
    }

    /// Whether the literal denotes text (a `String`).
    pub(crate) fn is_text(self) -> bool {
        matches!(self, Self::Plain | Self::Multiline | Self::Raw { .. })
    }
}

/// A decoded literal value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Decoded {
    Text(String),
    Char(char),
    Byte(u8),
    Bytes(Vec<u8>),
}

/// The first problem in a literal, with a byte range relative to the start of the literal token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiteralError {
    pub(crate) code: crate::Code,
    pub(crate) message: String,
    pub(crate) range: std::ops::Range<usize>,
}

impl LiteralError {
    fn new(code: crate::Code, message: impl Into<String>, range: std::ops::Range<usize>) -> Self {
        Self {
            code,
            message: message.into(),
            range,
        }
    }
}

/// Decode any string, char or byte literal token. This is the one decoder: the checker, the
/// evaluator and `decode_text` all call it, so every consumer gets the same value and the same
/// diagnostic ranges. Each form is decoded in one pass over the token.
pub(crate) fn decode(source: &str) -> Result<Decoded, LiteralError> {
    decode_marked(source, None)
}

/// [decode], where `hole` is the character that stands for an interpolation hole. A multiline line
/// that holds only holes and whitespace takes no margin.
fn decode_marked(source: &str, hole: Option<char>) -> Result<Decoded, LiteralError> {
    use crate::Code;
    let form = LiteralForm::of(source).ok_or_else(|| {
        LiteralError::new(
            Code::SyntaxUnterminatedString,
            "malformed literal",
            0..source.len(),
        )
    })?;
    match form {
        LiteralForm::Plain => {
            let body = quoted_body(source, 0, "\"", "\"", true)?;
            let mut value = String::with_capacity(body.len());
            decode_line(source, body, Escapes::Text, &mut |c| value.push(c))?;
            Ok(Decoded::Text(value))
        }
        LiteralForm::Multiline => {
            decode_multiline(source, 3, "\"\"\"", true, hole).map(Decoded::Text)
        }
        LiteralForm::Raw {
            hashes,
            multiline: true,
        } => {
            let close = format!("\"\"\"{}", "#".repeat(hashes));
            decode_multiline(source, 1 + hashes + 3, &close, false, hole).map(Decoded::Text)
        }
        LiteralForm::Raw { hashes, .. } => {
            let close = format!("\"{}", "#".repeat(hashes));
            let body = quoted_body(source, 1 + hashes, "\"", &close, false)?;
            raw_line(source, body.clone(), false)?;
            Ok(Decoded::Text(source[body].to_owned()))
        }
        LiteralForm::Char => {
            let body = quoted_body(source, 0, "'", "'", true)?;
            let mut chars = Vec::new();
            decode_line(source, body, Escapes::Char, &mut |c| chars.push(c))?;
            match chars.as_slice() {
                [c] => Ok(Decoded::Char(*c)),
                [] => Err(LiteralError::new(
                    Code::SyntaxCharLiteralLength,
                    "a char literal holds exactly one scalar value; this one is empty",
                    0..source.len(),
                )),
                _ => Err(LiteralError::new(
                    Code::SyntaxCharLiteralLength,
                    format!(
                        "a char literal holds exactly one scalar value; this one has {}",
                        chars.len()
                    ),
                    0..source.len(),
                )),
            }
        }
        LiteralForm::Byte => {
            let body = quoted_body(source, 1, "'", "'", true)?;
            let mut bytes = Vec::new();
            decode_bytes_line(source, body, &mut bytes)?;
            match bytes.as_slice() {
                [byte] => Ok(Decoded::Byte(*byte)),
                _ => Err(LiteralError::new(
                    Code::SyntaxCharLiteralLength,
                    "a byte literal holds exactly one byte",
                    0..source.len(),
                )),
            }
        }
        LiteralForm::Bytes => {
            let body = quoted_body(source, 1, "\"", "\"", true)?;
            let mut bytes = Vec::with_capacity(body.len());
            decode_bytes_line(source, body, &mut bytes)?;
            Ok(Decoded::Bytes(bytes))
        }
        LiteralForm::RawBytes { hashes } => {
            let close = format!("\"{}", "#".repeat(hashes));
            let body = quoted_body(source, 2 + hashes, "\"", &close, false)?;
            raw_line(source, body.clone(), true)?;
            Ok(Decoded::Bytes(source[body].as_bytes().to_vec()))
        }
    }
}

/// The body of a single-line literal: the range between its opening and closing delimiters.
fn quoted_body(
    source: &str,
    prefix: usize,
    open: &str,
    close: &str,
    escapes: bool,
) -> Result<std::ops::Range<usize>, LiteralError> {
    let start = prefix + open.len();
    let terminated = source.len() >= start + close.len()
        && source.ends_with(close)
        && !(escapes && ends_with_escape(&source[start..source.len() - close.len()]));
    if !terminated {
        return Err(unterminated(prefix + open.len()));
    }
    Ok(start..source.len() - close.len())
}

/// Whether the closing delimiter is escaped: an odd run of backslashes before it. Only forms with
/// escapes ask; in a raw literal a backslash is an ordinary character.
fn ends_with_escape(body: &str) -> bool {
    let run = body.len() - body.trim_end_matches('\\').len();
    run % 2 == 1
}

fn unterminated(open: usize) -> LiteralError {
    LiteralError::new(
        crate::Code::SyntaxUnterminatedString,
        "this literal has no closing delimiter",
        0..open,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Escapes {
    Text,
    Char,
}

/// Rule 20: raw control and bidirectional characters are errors in every literal.
fn check_raw_character(c: char, at: usize) -> Result<(), LiteralError> {
    let range = at..at + c.len_utf8();
    if matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
        return Err(LiteralError::new(
            crate::Code::SyntaxStringBidiControl,
            format!(
                "raw bidirectional control U+{:04X} in a literal; write it as `\\u{{{:x}}}`",
                c as u32, c as u32
            ),
            range,
        ));
    }
    if c != '\t' && c.is_control() {
        return Err(LiteralError::new(
            crate::Code::SyntaxStringControlCharacter,
            format!(
                "raw control character U+{:04X} in a literal; write it as an escape",
                c as u32
            ),
            range,
        ));
    }
    Ok(())
}

fn invalid_escape(range: std::ops::Range<usize>, message: &str) -> LiteralError {
    LiteralError::new(crate::Code::SyntaxStringEscape, message, range)
}

/// Decode one line of an escaped text or char literal. Returns whether the line ends with a
/// line-continuation backslash (only possible when the caller passes a multiline line).
fn decode_line(
    source: &str,
    body: std::ops::Range<usize>,
    escapes: Escapes,
    push: &mut impl FnMut(char),
) -> Result<bool, LiteralError> {
    let text = &source[body.clone()];
    let mut characters = text.char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        let at = body.start + offset;
        if character != '\\' {
            check_raw_character(character, at)?;
            push(character);
            continue;
        }
        match characters.next() {
            Some((_, '\\')) => push('\\'),
            Some((_, 'n')) => push('\n'),
            Some((_, 'r')) => push('\r'),
            Some((_, 't')) => push('\t'),
            Some((_, '0')) => push('\0'),
            Some((_, '"')) if escapes == Escapes::Text => push('"'),
            Some((_, '\'')) if escapes == Escapes::Char => push('\''),
            Some((_, 'u')) if characters.next_if(|&(_, ch)| ch == '{').is_some() => {
                let mut scalar = 0u32;
                let mut count = 0;
                while let Some((_, digit)) = characters.next_if(|&(_, ch)| ch.is_ascii_hexdigit()) {
                    count += 1;
                    if count <= 6 {
                        scalar = scalar * 16 + digit.to_digit(16).unwrap_or(0);
                    }
                }
                let close = characters.next_if(|&(_, ch)| ch == '}');
                if (1..=6).contains(&count)
                    && close.is_some()
                    && let Some(character) = char::from_u32(scalar)
                {
                    push(character);
                    continue;
                }
                let end = close.map_or_else(
                    || characters.peek().map_or(body.end, |&(i, _)| body.start + i),
                    |(i, _)| body.start + i + 1,
                );
                return Err(invalid_escape(
                    at..end,
                    "`\\u{...}` takes one to six hex digits naming a Unicode scalar value",
                ));
            }
            Some((_, '"')) => {
                return Err(invalid_escape(
                    at..at + 2,
                    "`\"` needs no escape in a char literal",
                ));
            }
            Some((_, '\'')) => {
                return Err(invalid_escape(
                    at..at + 2,
                    "`'` needs no escape in a string literal",
                ));
            }
            Some((_, '(')) if escapes == Escapes::Text => {
                return Err(invalid_escape(
                    at..at + 2,
                    "`\\(` starts an interpolation, which this literal cannot hold",
                ));
            }
            Some((end, invalid)) => {
                return Err(invalid_escape(
                    at..body.start + end + invalid.len_utf8(),
                    "invalid escape sequence",
                ));
            }
            None => return Ok(true),
        }
    }
    Ok(false)
}

/// Decode one line of an escaped byte or byte-string literal into bytes.
fn decode_bytes_line(
    source: &str,
    body: std::ops::Range<usize>,
    out: &mut Vec<u8>,
) -> Result<(), LiteralError> {
    let text = &source[body.clone()];
    let mut characters = text.char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        let at = body.start + offset;
        if character != '\\' {
            check_raw_character(character, at)?;
            if !character.is_ascii() {
                return Err(LiteralError::new(
                    crate::Code::SyntaxByteLiteralNonAscii,
                    format!(
                        "`{character}` is not ASCII; write its bytes as `\\xHH` escapes, or use `\"...\".bytes()`"
                    ),
                    at..at + character.len_utf8(),
                ));
            }
            out.push(character as u8);
            continue;
        }
        let byte = match characters.next() {
            Some((_, '\\')) => b'\\',
            Some((_, 'n')) => b'\n',
            Some((_, 'r')) => b'\r',
            Some((_, 't')) => b'\t',
            Some((_, '0')) => 0,
            Some((_, '"')) => b'"',
            Some((_, '\'')) => b'\'',
            Some((_, 'x')) => {
                let high = characters.next_if(|&(_, ch)| ch.is_ascii_hexdigit());
                let low = high.and_then(|_| characters.next_if(|&(_, ch)| ch.is_ascii_hexdigit()));
                match (high, low) {
                    (Some((_, high)), Some((_, low))) => {
                        (high.to_digit(16).unwrap_or(0) * 16 + low.to_digit(16).unwrap_or(0)) as u8
                    }
                    _ => {
                        let end = characters.peek().map_or(body.end, |&(i, _)| body.start + i);
                        return Err(invalid_escape(
                            at..end,
                            "`\\x` takes exactly two hex digits",
                        ));
                    }
                }
            }
            Some((_, 'u')) => {
                let mut end = at + 2;
                if characters.next_if(|&(_, ch)| ch == '{').is_some() {
                    for (i, ch) in characters.by_ref() {
                        end = body.start + i + ch.len_utf8();
                        if ch == '}' {
                            break;
                        }
                    }
                }
                return Err(LiteralError::new(
                    crate::Code::SyntaxByteLiteralEscape,
                    "`\\u{...}` names a character, not a byte; write the bytes as `\\xHH`",
                    at..end,
                ));
            }
            Some((end, invalid)) => {
                return Err(invalid_escape(
                    at..body.start + end + invalid.len_utf8(),
                    "invalid escape sequence",
                ));
            }
            None => return Err(invalid_escape(at..at + 1, "invalid escape sequence")),
        };
        out.push(byte);
    }
    Ok(())
}

/// Check one line of a raw literal: no escapes, but the same hygiene rules.
fn raw_line(source: &str, body: std::ops::Range<usize>, bytes: bool) -> Result<(), LiteralError> {
    for (offset, character) in source[body.clone()].char_indices() {
        let at = body.start + offset;
        check_raw_character(character, at)?;
        if bytes && !character.is_ascii() {
            return Err(LiteralError::new(
                crate::Code::SyntaxByteLiteralNonAscii,
                format!("`{character}` is not ASCII; a raw byte string holds ASCII only"),
                at..at + character.len_utf8(),
            ));
        }
    }
    Ok(())
}

/// Split `text` (starting at `base`) into lines, treating CRLF, LF and CR as one line break each.
/// Each line is a byte range without its line break.
fn split_lines(text: &str, base: usize) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                lines.push(base + start..base + index);
                index += 1;
                start = index;
            }
            b'\r' => {
                lines.push(base + start..base + index);
                index += if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = index;
            }
            _ => index += 1,
        }
    }
    lines.push(base + start..base + bytes.len());
    lines
}

/// Find the first closing delimiter after `open`. Escaped literals skip a backslash and the
/// character after it, so `\"""` is never a close.
fn find_close(source: &str, open: usize, close: &str, escaped: bool) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut index = open;
    while index < bytes.len() {
        if escaped && bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index..].starts_with(close.as_bytes()) {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// Decode a multiline literal (escaped or raw). `open` is the length of the opening delimiter and
/// prefix; `close` is the closing delimiter.
fn decode_multiline(
    source: &str,
    open: usize,
    close: &str,
    escaped: bool,
    hole: Option<char>,
) -> Result<String, LiteralError> {
    use crate::Code;
    let Some(end) =
        find_close(source, open, close, escaped).filter(|&end| end + close.len() == source.len())
    else {
        return Err(unterminated(open));
    };
    let lines = split_lines(&source[open..end], open);
    let empty = open..open;
    let (first, rest) = lines.split_first().unwrap_or((&empty, &[]));
    if !first.is_empty() || rest.is_empty() {
        let range = if first.is_empty() {
            0..open
        } else {
            first.clone()
        };
        return Err(LiteralError::new(
            Code::SyntaxMultilineOpen,
            "only a line break may follow the opening `\"\"\"`",
            range,
        ));
    }
    let at_end = end..end;
    let (closing, content) = rest.split_last().unwrap_or((&at_end, &[]));
    let margin = &source[closing.clone()];
    if let Some(offset) = margin.find(|c: char| c != ' ' && c != '\t') {
        return Err(LiteralError::new(
            Code::SyntaxMultilineClose,
            "only whitespace may precede the closing `\"\"\"` on its line",
            closing.start + offset..end,
        ));
    }
    let mut value = String::with_capacity(end - open);
    let mut join = false;
    for (index, line) in content.iter().enumerate() {
        let text = &source[line.clone()];
        if index > 0 && !join {
            value.push('\n');
        }
        join = false;
        if text.trim_matches([' ', '\t']).is_empty() {
            continue;
        }
        // A line of only holes sits where the author put it: the margin is optional there.
        let only_holes = hole.is_some_and(|hole| {
            text.contains(hole) && text.chars().all(|c| c == hole || c == ' ' || c == '\t')
        });
        if !text.starts_with(margin) && !only_holes {
            let leading = text.len() - text.trim_start_matches([' ', '\t']).len();
            let range = if leading == 0 {
                line.start..line.start + text.chars().next().map_or(0, char::len_utf8)
            } else {
                line.start..line.start + leading
            };
            return Err(LiteralError::new(
                Code::SyntaxStringIndent,
                format!(
                    "this line does not begin with the margin of the closing delimiter ({} {})",
                    margin.chars().count(),
                    if margin.chars().count() == 1 {
                        "character"
                    } else {
                        "characters"
                    }
                ),
                range,
            ));
        }
        let skip = if text.starts_with(margin) {
            margin.len()
        } else {
            0
        };
        let body = line.start + skip..line.end;
        if escaped {
            join = decode_line(source, body, Escapes::Text, &mut |c| value.push(c))?;
        } else {
            raw_line(source, body.clone(), false)?;
            value.push_str(&source[body]);
        }
    }
    Ok(value)
}

/// The decoded text of a string literal of any form, or `None` if it is malformed or not text.
pub(crate) fn string_value(source: &str) -> Option<String> {
    match decode(source) {
        Ok(Decoded::Text(text)) => Some(text),
        _ => None,
    }
}

/// The values of every `\u{...}` escape written in `source`, whether or not it is really an escape.
fn escaped_scalars(source: &str) -> Vec<u32> {
    source
        .split("\\u{")
        .skip(1)
        .filter_map(|rest| {
            let digits = rest.split('}').next()?;
            u32::from_str_radix(digits, 16).ok()
        })
        .collect()
}

/// Decode the text parts of an interpolated string. `holes` are the `\(...)` ranges relative to
/// `source`. The holes are set aside before decoding, so escapes, the multiline margin and the raw
/// character checks apply to the text exactly as they do to a literal with no holes, and the
/// source inside a hole is never subject to them. An error's range points into `source`.
pub(crate) fn interpolation_parts(
    source: &str,
    holes: &[std::ops::Range<usize>],
) -> Result<Vec<String>, LiteralError> {
    // A noncharacter stands in for each hole. It must be one that neither the source nor any
    // `\u{...}` escape in it can produce, or the split below would find a part that is not a hole.
    let escaped = escaped_scalars(source);
    let Some(sentinel) = ('\u{fdd0}'..='\u{fdef}')
        .chain([
            '\u{fffe}',
            '\u{ffff}',
            '\u{1fffe}',
            '\u{1ffff}',
            '\u{10fffe}',
            '\u{10ffff}',
        ])
        .find(|c| !source.contains(*c) && !escaped.contains(&(*c as u32)))
    else {
        return Err(LiteralError::new(
            crate::Code::SyntaxStringEscape,
            "cannot separate the text of this interpolated string",
            0..source.len(),
        ));
    };
    let mut text = String::with_capacity(source.len());
    let mut shifts = Vec::with_capacity(holes.len());
    let mut last = 0;
    for hole in holes {
        let Some(part) = source.get(last..hole.start) else {
            break;
        };
        text.push_str(part);
        text.push(sentinel);
        shifts.push((text.len(), hole.end));
        last = hole.end;
    }
    text.push_str(source.get(last..).unwrap_or_default());
    let map = |at: usize| {
        let (text_base, source_base) = shifts
            .iter()
            .rev()
            .find(|(text_at, _)| at >= *text_at)
            .copied()
            .unwrap_or((0, 0));
        source_base + (at - text_base)
    };
    match decode_marked(&text, Some(sentinel)) {
        Ok(Decoded::Text(value)) => {
            let parts: Vec<String> = value.split(sentinel).map(str::to_owned).collect();
            if parts.len() == holes.len() + 1 {
                Ok(parts)
            } else {
                Err(LiteralError::new(
                    crate::Code::SyntaxStringEscape,
                    "cannot separate the text of this interpolated string",
                    0..source.len(),
                ))
            }
        }
        Ok(_) => Err(LiteralError::new(
            crate::Code::SyntaxStringEscape,
            "only strings can interpolate",
            0..source.len(),
        )),
        Err(mut error) => {
            error.range = map(error.range.start)..map(error.range.end);
            Err(error)
        }
    }
}

/// Whether an escaped string literal contains a `\(` hole. Raw strings have none.
pub(crate) fn has_interpolation(source: &str) -> bool {
    if source.starts_with('r') || source.starts_with('b') {
        return false;
    }
    let bytes = source.as_bytes();
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == b'\\' {
            if bytes[index + 1] == b'(' {
                return true;
            }
            index += 2;
        } else {
            index += 1;
        }
    }
    false
}

pub(crate) fn literal_error(source: &str) -> Option<LiteralError> {
    decode(source).err()
}

#[cfg(test)]
mod tests {
    use super::{Decoded, decode, interpolation_parts};
    use crate::Code;

    fn text(source: &str) -> String {
        match decode(source) {
            Ok(Decoded::Text(text)) => text,
            other => panic!("{source:?}: {other:?}"),
        }
    }

    fn error(source: &str) -> (Code, std::ops::Range<usize>) {
        let error = decode(source).expect_err(source);
        (error.code, error.range)
    }

    #[test]
    fn plain_strings_keep_the_strict_escape_list() {
        assert_eq!(text(r#""She said \"ready\".\n""#), "She said \"ready\".\n");
        assert_eq!(text(r#""\u{2744}""#), "\u{2744}");
        assert_eq!(text(r#""\01""#), "\u{0}1");
        assert_eq!(error(r#""a\qb""#), (Code::SyntaxStringEscape, 2..4));
        assert_eq!(error(r#""\u{d800}""#), (Code::SyntaxStringEscape, 1..9));
        assert_eq!(error(r#""it\'s""#), (Code::SyntaxStringEscape, 3..5));
        assert_eq!(error(r#""a \(b)""#), (Code::SyntaxStringEscape, 3..5));
        assert_eq!(error("\"open"), (Code::SyntaxUnterminatedString, 0..1));
        assert_eq!(error(r#""ends\""#), (Code::SyntaxUnterminatedString, 0..1));
    }

    #[test]
    fn raw_strings_take_no_escapes() {
        assert_eq!(text(r#"r"C:\temp\new""#), r"C:\temp\new");
        assert_eq!(text(r###"r#"say "hi" \d+"#"###), r#"say "hi" \d+"#);
        assert_eq!(text(r#"r"""#), "");
        assert_eq!(
            error(r##"r#"open"##),
            (Code::SyntaxUnterminatedString, 0..3)
        );
    }

    #[test]
    fn raw_strings_may_end_in_a_backslash() {
        assert_eq!(text(r#"r"\""#), "\\");
        assert_eq!(text(r#"r"C:\""#), "C:\\");
        assert_eq!(text(r#"r"\\""#), "\\\\");
        assert_eq!(text(r###"r#"a\"#"###), "a\\");
        assert_eq!(decode(r#"br"\""#).ok(), Some(Decoded::Bytes(vec![b'\\'])));
        // A cooked literal still treats the backslash as escaping the quote.
        assert_eq!(error(r#""\""#).0, Code::SyntaxUnterminatedString);
    }

    #[test]
    fn a_hole_and_an_escaped_noncharacter_split_cleanly() {
        let source = r#""a \u{fdd0} \u{10ffff} \(x) b""#;
        let hole = source.find("\\(").unwrap()..source.find(") b").unwrap() + 1;
        let parts = interpolation_parts(source, &[hole]).unwrap();
        assert_eq!(
            parts,
            vec!["a \u{fdd0} \u{10ffff} ".to_owned(), " b".to_owned()]
        );
    }

    #[test]
    fn a_line_of_only_a_hole_takes_no_margin() {
        let source = "\"\"\"\n    one\n\\(name)\n    two\n    \"\"\"";
        let start = source.find("\\(").unwrap();
        let parts = interpolation_parts(source, std::slice::from_ref(&(start..start + 7))).unwrap();
        assert_eq!(parts, vec!["one\n".to_owned(), "\ntwo".to_owned()]);
        // Text that is not a hole still needs the margin.
        let bad = "\"\"\"\n    one\nx\\(name)\n    \"\"\"";
        let start = bad.find("\\(").unwrap();
        assert_eq!(
            interpolation_parts(bad, std::slice::from_ref(&(start..start + 7)))
                .unwrap_err()
                .code,
            Code::SyntaxStringIndent
        );
    }

    #[test]
    fn multiline_strings_strip_the_closing_margin() {
        let poem = "\"\"\"\n    Roses are red,\n      violets are blue.\n    \"\"\"";
        assert_eq!(text(poem), "Roses are red,\n  violets are blue.");
        let trailing = "\"\"\"\n    line\n\n    \"\"\"";
        assert_eq!(text(trailing), "line\n");
        let blank = "\"\"\"\n    a\n\n    b\n    \"\"\"";
        assert_eq!(text(blank), "a\n\nb");
        let crlf = "\"\"\"\r\n    a\r\n    b\r\n    \"\"\"";
        assert_eq!(text(crlf), "a\nb");
        let joined = "\"\"\"\n    one \\\n    two\n    \"\"\"";
        assert_eq!(text(joined), "one two");
        let quotes = "\"\"\"\n    say \"hi\" and \"\" and \\\"\"\"\n    \"\"\"";
        assert_eq!(text(quotes), "say \"hi\" and \"\" and \"\"\"");
        let raw = "r\"\"\"\r\n  a\\n\r\n  \"\"\"";
        assert_eq!(text(raw), "a\\n");
    }

    #[test]
    fn multiline_errors_point_at_the_offending_text() {
        let indent = "\"\"\"\n    one\n  two\n    \"\"\"";
        assert_eq!(error(indent), (Code::SyntaxStringIndent, 12..14));
        let tab = "\"\"\"\n    one\n\tone\n    \"\"\"";
        assert_eq!(error(tab).0, Code::SyntaxStringIndent);
        assert_eq!(error("\"\"\" x\n    \"\"\"").0, Code::SyntaxMultilineOpen);
        assert_eq!(
            error("\"\"\"\n    y\n    z\"\"\"").0,
            Code::SyntaxMultilineClose
        );
        assert_eq!(error("\"\"\"\n    y\n").0, Code::SyntaxUnterminatedString);
        let space = "\"\"\"\n    one \\ \n    two\n    \"\"\"";
        assert_eq!(error(space).0, Code::SyntaxStringEscape);
    }

    #[test]
    fn chars_hold_one_scalar() {
        assert_eq!(decode("'a'"), Ok(Decoded::Char('a')));
        assert_eq!(decode(r"'\''"), Ok(Decoded::Char('\'')));
        assert_eq!(decode("'\"'"), Ok(Decoded::Char('"')));
        assert_eq!(decode(r"'\u{2744}'"), Ok(Decoded::Char('\u{2744}')));
        assert_eq!(error("'ab'").0, Code::SyntaxCharLiteralLength);
        assert_eq!(error("''").0, Code::SyntaxCharLiteralLength);
        assert_eq!(error(r"'e\u{301}'").0, Code::SyntaxCharLiteralLength);
        assert_eq!(error(r#"'it\"s'"#), (Code::SyntaxStringEscape, 3..5));
    }

    #[test]
    fn bytes_are_ascii_and_hex_escapes() {
        assert_eq!(
            decode(r#"b"\x7fELF""#),
            Ok(Decoded::Bytes(vec![0x7f, b'E', b'L', b'F']))
        );
        assert_eq!(decode("b'A'"), Ok(Decoded::Byte(b'A')));
        assert_eq!(decode(r"b'\xff'"), Ok(Decoded::Byte(0xff)));
        assert_eq!(
            decode(r###"br#"\x00"#"###),
            Ok(Decoded::Bytes(br"\x00".to_vec()))
        );
        assert_eq!(
            error(r#"b"caf\u{e9}""#),
            (Code::SyntaxByteLiteralEscape, 5..11)
        );
        assert_eq!(
            error("b\"caf\u{e9}\""),
            (Code::SyntaxByteLiteralNonAscii, 5..7)
        );
        assert_eq!(error(r#"b"\x7""#).0, Code::SyntaxStringEscape);
    }

    #[test]
    fn raw_control_and_bidi_characters_are_rejected() {
        assert_eq!(text("\"a\tb\""), "a\tb");
        assert_eq!(
            error("\"a\u{7}b\""),
            (Code::SyntaxStringControlCharacter, 2..3)
        );
        assert_eq!(
            error("\"a\u{202e}b\""),
            (Code::SyntaxStringBidiControl, 2..5)
        );
        assert_eq!(error("r\"\u{2066}\"").0, Code::SyntaxStringBidiControl);
        assert_eq!(error("'\u{0}'").0, Code::SyntaxStringControlCharacter);
        assert_eq!(error("b\"\u{1b}\"").0, Code::SyntaxStringControlCharacter);
    }
}
