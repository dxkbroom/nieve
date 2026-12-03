use super::types::Primitive;

pub(super) fn number_type(
    primitive: Option<Primitive>,
    target: &str,
    value: &str,
    fractional: bool,
) -> Result<(), String> {
    let digits = value.replace('_', "");
    let unsigned_digits = digits.strip_prefix('-').unwrap_or(&digits);
    let (radix, magnitude) = match unsigned_digits.as_bytes().get(..2) {
        Some(b"0x" | b"0X") => (16, &unsigned_digits[2..]),
        Some(b"0b" | b"0B") => (2, &unsigned_digits[2..]),
        Some(b"0o" | b"0O") => (8, &unsigned_digits[2..]),
        _ => (10, unsigned_digits),
    };
    let primitive = primitive.map(Primitive::hook).unwrap_or_default();
    let out_of_range = || format!("numeric literal is out of range for `{target}`");
    match primitive {
        "float64" | "float32" => {
            if radix != 10 {
                return Err(format!("`{target}` requires decimal input"));
            }
            let finite = if primitive == "float32" {
                digits.parse::<f32>().is_ok_and(f32::is_finite)
            } else {
                digits.parse::<f64>().is_ok_and(f64::is_finite)
            };
            return finite.then_some(()).ok_or_else(out_of_range);
        }
        _ => {}
    }
    let (signed, width) = match primitive {
        "int8" => (true, 8),
        "int16" => (true, 16),
        "int32" => (true, 32),
        "int64" => (true, 64),
        "int128" => (true, 128),
        "uint8" => (false, 8),
        "uint16" => (false, 16),
        "uint32" => (false, 32),
        "uint64" => (false, 64),
        "uint128" => (false, 128),
        _ => return Err(format!("unknown numeric literal target `{target}`")),
    };
    if fractional {
        return Err(format!("`{target}` requires an integer literal"));
    }
    let negative = digits.starts_with('-');
    let limit = match (signed, negative, width) {
        (false, true, _) => return Err(out_of_range()),
        (false, false, 128) => u128::MAX,
        (false, false, width) => (1 << width) - 1,
        (true, true, width) => 1 << (width - 1),
        (true, false, width) => (1 << (width - 1)) - 1,
    };
    u128::from_str_radix(magnitude, radix)
        .ok()
        .filter(|value| *value <= limit)
        .map(|_| ())
        .ok_or_else(out_of_range)
}

pub(super) fn string_escape_error(source: &str) -> Option<std::ops::Range<usize>> {
    let mut characters = source[1..source.len() - 1].char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        if character != '\\' {
            continue;
        }
        match characters.next() {
            Some((_, '"' | '\\' | 'n' | 'r' | 't' | '0')) => {}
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
                if (1..=6).contains(&count) && close.is_some() && char::from_u32(scalar).is_some() {
                    continue;
                }
                let end = close.map_or_else(
                    || characters.peek().map_or(source.len() - 2, |&(i, _)| i + 1),
                    |(i, _)| i + 2,
                );
                return Some(offset + 1..end);
            }
            Some((end, invalid)) => return Some(offset + 1..end + invalid.len_utf8() + 1),
            None => return Some(offset + 1..offset + 2),
        }
    }
    None
}
