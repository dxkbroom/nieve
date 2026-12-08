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

pub(crate) fn string_value(source: &str) -> Option<String> {
    let mut value = String::new();
    decode_string(source, |character| value.push(character)).ok()?;
    Some(value)
}

pub(super) fn string_escape_error(source: &str) -> Option<std::ops::Range<usize>> {
    decode_string(source, |_| {}).err()
}

fn decode_string(source: &str, mut push: impl FnMut(char)) -> Result<(), std::ops::Range<usize>> {
    let contents = source
        .strip_prefix('"')
        .and_then(|source| source.strip_suffix('"'))
        .ok_or(0..source.len())?;
    let mut characters = contents.char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        if character != '\\' {
            push(character);
            continue;
        }
        match characters.next() {
            Some((_, ch @ ('"' | '\\'))) => push(ch),
            Some((_, 'n')) => push('\n'),
            Some((_, 'r')) => push('\r'),
            Some((_, 't')) => push('\t'),
            Some((_, '0')) => push('\0'),
            Some((_, 'u')) if characters.next_if(|&(_, ch)| ch == '{').is_some() => {
                let mut scalar = 0;
                let mut count = 0;
                while let Some((_, digit)) = characters.next_if(|&(_, ch)| ch.is_ascii_hexdigit()) {
                    count += 1;
                    if count <= 6 {
                        scalar = scalar * 16 + digit.to_digit(16).unwrap();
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
                    || characters.peek().map_or(source.len() - 2, |&(i, _)| i + 1),
                    |(i, _)| i + 2,
                );
                return Err(offset + 1..end);
            }
            Some((end, invalid)) => return Err(offset + 1..end + invalid.len_utf8() + 1),
            None => return Err(offset + 1..offset + 2),
        }
    }
    Ok(())
}
