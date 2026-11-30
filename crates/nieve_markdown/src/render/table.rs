use pulldown_cmark::Alignment;
use unicode_width::UnicodeWidthStr;

use crate::{Line, Role};

pub(super) struct Table {
    alignment: Vec<Alignment>,
    rows: Vec<Vec<Line>>,
    row: Vec<Line>,
}

impl Table {
    pub(super) fn new(alignment: Vec<Alignment>) -> Self {
        Self {
            alignment,
            rows: Vec::new(),
            row: Vec::new(),
        }
    }

    pub(super) fn cell(&mut self, line: Line) {
        self.row.push(line);
    }

    pub(super) fn end_row(&mut self) {
        self.rows.push(std::mem::take(&mut self.row));
    }

    pub(super) fn format(self, width: usize) -> Vec<Line> {
        let mut widths = vec![1; self.alignment.len()];
        for row in &self.rows {
            for (column, cell) in widths.iter_mut().zip(row) {
                *column = (*column).max(cell.text.width());
            }
        }
        let limit = width.saturating_sub(3 * widths.len().saturating_sub(1));
        while widths.iter().sum::<usize>() > limit {
            let Some(largest) = widths.iter_mut().max() else {
                break;
            };
            if *largest <= 8 {
                break;
            }
            *largest -= 1;
        }
        let separator = |symbol: &str, edge: &str| {
            widths
                .iter()
                .map(|width| symbol.repeat(*width))
                .collect::<Vec<_>>()
                .join(edge)
        };
        let mut lines = Vec::new();
        for (index, row) in self.rows.into_iter().enumerate() {
            let columns: Vec<_> = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| cell.wrapped(*width))
                .collect();
            let height = columns.iter().map(Vec::len).max().unwrap_or_default();
            for y in 0..height {
                let mut line = Line::default();
                for (column, width) in widths.iter().enumerate() {
                    if column != 0 {
                        line.push(" │ ", Some(Role::Guide), None);
                    }
                    let mut cell = columns
                        .get(column)
                        .and_then(|column| column.get(y))
                        .cloned()
                        .unwrap_or_default();
                    if index == 0 && cell.spans.is_empty() {
                        cell = Line::styled(&cell.text, Role::Strong);
                    }
                    let pad = width.saturating_sub(cell.text.width());
                    let left = match self.alignment[column] {
                        Alignment::Right => pad,
                        Alignment::Center => pad / 2,
                        _ => 0,
                    };
                    line.push(&" ".repeat(left), None, None);
                    line.append(cell);
                    line.push(&" ".repeat(pad - left), None, None);
                }
                lines.push(line);
            }
            if index == 0 {
                lines.push(Line::styled(&separator("─", "─┼─"), Role::Guide));
            }
        }
        lines
    }
}
