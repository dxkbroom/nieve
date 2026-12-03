use std::ops::Range;

use lsp_types::{Position, Range as LspRange};
use nieve_base::position::LineColumn;

pub(super) fn byte_offset(text: &str, position: Position) -> Option<usize> {
    nieve_base::position::byte_offset(
        text,
        LineColumn {
            line: position.line,
            column: position.character,
        },
    )
}

pub(super) fn lsp_range(text: &str, span: Range<usize>) -> LspRange {
    LspRange::new(position(text, span.start), position(text, span.end))
}

pub(super) fn position(text: &str, offset: usize) -> Position {
    let LineColumn { line, column } = nieve_base::position::line_column(text, offset);
    Position::new(line, column)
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
