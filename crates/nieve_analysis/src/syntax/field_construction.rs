use std::collections::HashSet;

use tree_sitter::Node;

use super::{Completion, CompletionEdit, argument_label::separator_follows, call};
use crate::SymbolKind;

/// Return the complete set of candidates when the cursor is in a field label slot.
pub(super) fn complete<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
) -> Option<Vec<Completion<'a>>> {
    let prefix = source
        .get(..offset)?
        .rsplit(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .next()?;
    if offset
        .checked_sub(1)
        .and_then(|start| root.descendant_for_byte_range(start, offset))
        .is_some_and(|node| matches!(node.kind(), "comment" | "doc_comment_line"))
    {
        return None;
    }
    let start = offset - prefix.len();
    let separator = call::tokens_before(root, start).next()?;
    if !matches!(separator.kind(), "{" | ",") {
        return None;
    }
    let mut construction = separator.parent()?;
    // A comma after the last argument is parsed as an error while editing.
    while construction.is_error() {
        construction = construction.parent()?;
    }
    if construction.kind() != "field_construction" {
        return None;
    }

    let Some(record) = owning_struct(construction) else {
        return Some(Vec::new());
    };
    let end = offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
    let colon_ready = separator_follows(&source[end..]);
    let mut cursor = construction.walk();
    let mut seen: HashSet<_> = construction
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument")
        .filter_map(|argument| {
            argument.child_by_field_name("label").or_else(|| {
                let value = argument.child_by_field_name("value")?;
                // A label with a missing value may be recovered as a bare identifier.
                (value.kind() == "identifier" && separator_follows(&source[value.end_byte()..]))
                    .then_some(value)
            })
        })
        .filter(|label| label.start_byte() != start)
        .filter_map(|label| source.get(label.byte_range()))
        .collect();
    let mut cursor = record.walk();
    Some(
        record
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "struct_field")
            .filter_map(|field| {
                let name = source.get(field.child_by_field_name("name")?.byte_range())?;
                (name.starts_with(prefix) && seen.insert(name)).then_some(Completion {
                    name: name.into(),
                    signature: source.get(field.byte_range())?.into(),
                    kind: SymbolKind::ArgumentLabel,
                    edit: Some(CompletionEdit {
                        range: start..end,
                        snippet: None,
                        replacement: if colon_ready {
                            name.to_owned()
                        } else {
                            format!("{name}: ")
                        },
                    }),
                })
            })
            .collect(),
    )
}

fn owning_struct(mut node: Node<'_>) -> Option<Node<'_>> {
    let start = node.start_byte();
    while node.kind() != "initializer_declaration" {
        node = node.parent()?;
    }
    if !node
        .child_by_field_name("body")?
        .byte_range()
        .contains(&start)
    {
        return None;
    }
    node.parent()
        .filter(|node| node.kind() == "struct_declaration")
}

#[cfg(test)]
mod tests {
    use crate::SymbolKind;

    #[test]
    fn offers_only_unused_fields_in_label_slots() {
        let cases = [
            ("Self { ¦ }", &["offset", "length", "attempts"][..]),
            ("Self { le¦ }", &["length"]),
            ("Self { of¦fset: offset, length: length }", &["offset"]),
            ("Self { ¦, offset: offset }", &["length", "attempts"]),
            (
                "Self { offset: add(offset, 1), ¦ }",
                &["length", "attempts"],
            ),
            (
                "Self { offset: offset, length: length, attempts: 0, ¦ }",
                &[],
            ),
            ("Self { offset: , ¦ }", &["length", "attempts"]),
            ("Self { wrong¦ }", &[]),
        ];
        for (expression, expected) in cases {
            let marked = format!(
                "const LIMIT = 10;
                struct Chunk {{ offset: Int, length: Int, var attempts: Int = 0,
                    init(offset: Int, length: Int) {{ {expression} }}
                }}"
            );
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
            let names: Vec<_> = items.iter().map(|item| item.name.as_ref()).collect();
            assert_eq!(names, expected, "{expression}");
            for item in items {
                let edit = item.edit.unwrap();
                assert_eq!(item.kind, SymbolKind::ArgumentLabel);
                if expression.contains("of¦fset:") {
                    assert_eq!(edit.replacement, "offset");
                    assert_eq!(&source[edit.range], "offset");
                } else {
                    assert_eq!(edit.replacement, format!("{}: ", item.name));
                }
            }
        }
    }

    #[test]
    fn keeps_expression_completion_inside_field_values() {
        for expression in ["Self { offset: of¦ }", "Self { offset: add(1, of¦) }"] {
            let marked =
                format!("struct Chunk {{ offset: Int, init(offset: Int) {{ {expression} }} }}");
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
            assert_eq!(items.len(), 1, "{expression}");
            assert_eq!(items[0].kind, SymbolKind::Parameter);
            assert_eq!(items[0].name, "offset");
        }
    }
}
