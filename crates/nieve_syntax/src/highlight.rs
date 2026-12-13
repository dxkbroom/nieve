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

include!(concat!(env!("OUT_DIR"), "/top_level_items.rs"));

pub(super) fn has_top_level_item(root: Node<'_>) -> bool {
    root.named_children(&mut root.walk())
        .any(|node| TOP_LEVEL_ITEMS.contains(&node.kind()))
}

/// Highlight a reference fence, which holds either source items or an expression.
pub fn highlight_fragment(code: &str) -> Result<Vec<Highlight>, String> {
    let parsed = crate::parse(code)?;
    if has_top_level_item(parsed.root()) {
        return Ok(parsed.highlights(code));
    }
    let prefix = "function example() -> Int {\n";
    let wrapped = format!("{prefix}{code}\n}}");
    Ok(crate::parse(&wrapped)?
        .highlights(&wrapped)
        .into_iter()
        .filter_map(|item| {
            let start = item.span.start.checked_sub(prefix.len())?;
            let end = item.span.end.checked_sub(prefix.len())?;
            (end <= code.len()).then_some(Highlight {
                span: start..end,
                kind: item.kind,
            })
        })
        .collect())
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
            // The terminal palette has one text color, so chars and escapes share it.
            "string" | "character" | "string.escape" | "punctuation.special" => {
                HighlightKind::String
            }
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

    #[test]
    fn the_item_list_matches_the_grammar_node_types() {
        let text = include_str!("../../tree-sitter-nieve/src/node-types.json");
        let nodes: serde_json::Value = serde_json::from_str(text).unwrap();
        let root = nodes
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["type"] == "source_file")
            .unwrap();
        let mut expected: Vec<_> = root["children"]["types"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|child| child["named"] == true)
            .map(|child| child["type"].as_str().unwrap())
            .collect();
        expected.sort_unstable();
        assert_eq!(super::TOP_LEVEL_ITEMS, expected.as_slice());
        let language: tree_sitter::Language = tree_sitter_nieve::LANGUAGE.into();
        for kind in super::TOP_LEVEL_ITEMS {
            assert_ne!(language.id_for_node_kind(kind, true), 0, "{kind}");
        }
    }

    #[test]
    fn every_top_level_item_lowers_and_is_not_wrapped() {
        let source = indoc! {r#"
            #![meta::doc(#:md("Items."))]
            pub function area() -> Int { 1 }
            struct Point { x: Int }
            enum Color { Red }
            const LIMIT = 1;
            operation combine;
            impl Equatable for Point { function equals(self, _ other: Point) -> Bool { true } }
            impl Point { function x(self) -> Int { self.x } }
            type Count = Int;
            trait Shape { function area(self) -> Int; }
            attribute marker();
            diagnostic unused_value;
            requirement logger: Int;
        "#};
        let parsed = parse(source).unwrap();
        let root = parsed.root();
        let mut kinds: Vec<_> = root
            .named_children(&mut root.walk())
            .map(|node| {
                assert!(
                    crate::ast::Item::from_node(node, source).is_some(),
                    "{}",
                    node.kind()
                );
                node.kind()
            })
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds, super::TOP_LEVEL_ITEMS);
        for kind in kinds {
            let start = root
                .named_children(&mut root.walk())
                .find(|node| node.kind() == kind)
                .unwrap()
                .byte_range();
            let fragment = &source[start];
            let highlights = super::highlight_fragment(fragment).unwrap();
            assert!(
                highlights
                    .iter()
                    .all(|highlight| highlight.span.end <= fragment.len()),
                "{kind}"
            );
            assert!(
                super::has_top_level_item(parse(fragment).unwrap().root()),
                "{kind}"
            );
        }
    }
}
