use std::{ops::Range, sync::OnceLock};

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

#[derive(Clone, Copy, PartialEq, Eq)]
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
        let highlights = include_str!("../../../editors/nvim/queries/nieve/highlights.scm");
        Query::new(&tree_sitter_nieve::LANGUAGE.into(), highlights)
            .expect("Nieve highlight query matches its grammar")
    });
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(query, root, source.as_bytes());
    let mut highlights = Vec::new();
    while let Some((matched, index)) = captures.next() {
        let capture = matched.captures[*index];
        let kind = match query.capture_names()[capture.index as usize] {
            "keyword" | "keyword.function" | "constant.builtin" => HighlightKind::Keyword,
            "comment" => HighlightKind::Comment,
            "number" => HighlightKind::Number,
            "string" => HighlightKind::String,
            "type" => HighlightKind::Type,
            "function" | "function.call" | "attribute" => HighlightKind::Function,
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

#[cfg(test)]
mod tests {
    use super::HighlightKind;
    use crate::parse;
    use indoc::indoc;

    #[test]
    fn highlights_annotation_paths_and_call_argument_labels() {
        let source = indoc! {r#"
            #[tools::label(text: "tiles")]
            function tiles() -> Int { count(limit: 4) }
        "#};
        let parsed = parse(source).unwrap();
        let highlights = parsed.highlights(source);
        for (text, kind) in [
            ("tools::label", HighlightKind::Function),
            ("text", HighlightKind::Parameter),
            ("limit", HighlightKind::Parameter),
        ] {
            assert!(highlights.iter().any(|highlight| {
                &source[highlight.span.clone()] == text && highlight.kind == kind
            }));
        }
    }

    #[test]
    fn highlights_inherent_impls_and_method_calls() {
        let source = indoc! {r#"
            impl User {
                function display_name(self) -> String { self.name }
            }
            function show(user: User) -> String { user.display_name() }
        "#};
        let parsed = parse(source).unwrap();
        let highlights = parsed.highlights(source);
        let has = |needle: &str, kind: HighlightKind| {
            let start = source.find(needle).unwrap();
            highlights
                .iter()
                .any(|highlight| highlight.span.start == start && highlight.kind == kind)
        };
        assert!(has("impl", HighlightKind::Keyword));
        assert!(has("User", HighlightKind::Type));
        assert!(has("display_name", HighlightKind::Function));
        assert!(has("self", HighlightKind::Parameter));
        let call = source.rfind("display_name").unwrap();
        assert!(highlights.iter().any(|highlight| {
            highlight.span.start == call && highlight.kind == HighlightKind::Function
        }));
    }
}
