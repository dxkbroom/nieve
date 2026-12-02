use std::{ops::Range, sync::OnceLock};

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

#[derive(Clone, Copy)]
pub enum HighlightKind {
    Keyword,
    Comment,
    Number,
    String,
    Type,
    Function,
    Parameter,
}

pub struct Highlight {
    pub span: Range<usize>,
    pub kind: HighlightKind,
}

pub(super) fn collect(root: Node<'_>, source: &str) -> Vec<Highlight> {
    static QUERY: OnceLock<Query> = OnceLock::new();
    let query = QUERY.get_or_init(|| {
        let highlights = include_str!("../../../../editors/nvim/queries/nieve/highlights.scm");
        Query::new(&tree_sitter_nieve::LANGUAGE.into(), highlights)
            .expect("Nieve highlight query matches its grammar")
    });
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(query, root, source.as_bytes());
    let mut highlights = Vec::new();
    while let Some((matched, index)) = captures.next() {
        let capture = matched.captures[*index];
        let kind = match query.capture_names()[capture.index as usize] {
            "keyword" | "keyword.function" => HighlightKind::Keyword,
            "comment" => HighlightKind::Comment,
            "number" => HighlightKind::Number,
            "string" => HighlightKind::String,
            "type" => HighlightKind::Type,
            "function" | "function.call" => HighlightKind::Function,
            "variable.parameter" => HighlightKind::Parameter,
            _ => continue,
        };
        let span = capture.node.byte_range();
        if !span.is_empty() {
            highlights.push(Highlight { span, kind });
        }
    }
    highlights
}
