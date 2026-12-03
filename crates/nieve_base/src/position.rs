//! Conversions between byte offsets and line/UTF-16 column positions.
//!
//! Protocol crates wrap these in their own position types. Lines are zero-based; columns count
//! UTF-16 code units, and a trailing `\r` before `\n` is not part of the line.

/// A zero-based line and UTF-16 column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineColumn {
    pub line: u32,
    pub column: u32,
}

/// Convert a line and UTF-16 column to a byte offset in `text`.
pub fn byte_offset(text: &str, position: LineColumn) -> Option<usize> {
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        if index == position.line as usize {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let mut column = 0;
            for (offset, character) in line.char_indices() {
                if column == position.column {
                    return Some(start + offset);
                }
                column += character.len_utf16() as u32;
            }
            return (column == position.column).then_some(start + line.len());
        }
        start += line.len() + 1;
    }
    None
}

/// Convert a byte offset in `text` to a line and UTF-16 column.
pub fn line_column(text: &str, offset: usize) -> LineColumn {
    let prefix = &text[..offset];
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() as u32;
    let column = prefix.rsplit('\n').next().unwrap_or_default();
    let column = column.strip_suffix('\r').unwrap_or(column);
    LineColumn {
        line,
        column: column.encode_utf16().count() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::{LineColumn, byte_offset, line_column};

    #[test]
    fn round_trips_utf16_columns() {
        let text = "let a = 1\r\nlet é𝄞 = 2\n";
        let offset = text.find('=').unwrap();
        let first = line_column(text, offset);
        assert_eq!(first, LineColumn { line: 0, column: 6 });
        assert_eq!(byte_offset(text, first), Some(offset));
        let offset = text.rfind('=').unwrap();
        let second = line_column(text, offset);
        assert_eq!(second, LineColumn { line: 1, column: 8 });
        assert_eq!(byte_offset(text, second), Some(offset));
    }

    #[test]
    fn rejects_positions_inside_a_surrogate_pair_or_past_the_line() {
        let text = "𝄞x";
        assert_eq!(byte_offset(text, LineColumn { line: 0, column: 1 }), None);
        assert_eq!(
            byte_offset(text, LineColumn { line: 0, column: 3 }),
            Some(text.len())
        );
        assert_eq!(byte_offset(text, LineColumn { line: 0, column: 4 }), None);
        assert_eq!(byte_offset(text, LineColumn { line: 2, column: 0 }), None);
    }
}
