use std::ops::Range;

use lsp_types::{Position, Range as LspRange};

pub(super) fn byte_offset(text: &str, position: Position) -> Option<usize> {
    let mut start = 0;
    for (index, line) in text.split('\n').enumerate() {
        if index == position.line as usize {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let mut column = 0;
            for (offset, character) in line.char_indices() {
                if column == position.character {
                    return Some(start + offset);
                }
                column += character.len_utf16() as u32;
            }
            return (column == position.character).then_some(start + line.len());
        }
        start += line.len() + 1;
    }
    None
}

pub(super) fn lsp_range(text: &str, span: Range<usize>) -> LspRange {
    LspRange::new(position(text, span.start), position(text, span.end))
}

pub(super) fn position(text: &str, offset: usize) -> Position {
    let prefix = &text[..offset];
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() as u32;
    let column = prefix.rsplit('\n').next().unwrap_or_default();
    let column = column.strip_suffix('\r').unwrap_or(column);
    Position::new(line, column.encode_utf16().count() as u32)
}

pub(super) fn from_cli(text: &str, coordinate: &str) -> Option<Position> {
    let (line, column) = coordinate.split_once(':')?;
    let line = line.parse::<u32>().ok()?.checked_sub(1)?;
    let column = column.parse::<usize>().ok()?.checked_sub(1)?;
    let content = text.split('\n').nth(line as usize)?;
    let content = content.strip_suffix('\r').unwrap_or(content);
    if column > content.chars().count() {
        return None;
    }
    let units = content
        .chars()
        .take(column)
        .map(char::len_utf16)
        .sum::<usize>();
    Some(Position::new(line, units as u32))
}
