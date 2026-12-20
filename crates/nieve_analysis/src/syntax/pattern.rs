use tree_sitter::Node;

use super::{Completion, CompletionEdit, argument_label::separator_follows, call, symbol};
use crate::semantic::{SemanticModel, SymbolKind};

pub(super) fn completions<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    model: &SemanticModel,
) -> Option<Vec<Completion<'a>>> {
    let before = source.get(..offset)?;
    if offset
        .checked_sub(1)
        .and_then(|start| root.descendant_for_byte_range(start, offset))
        .is_some_and(|node| matches!(node.kind(), "comment" | "doc_comment_line"))
    {
        return None;
    }
    let prefix = before
        .rsplit(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .next()?;
    let start = offset - prefix.len();
    if let Some(items) = complete_match(root, source, offset, model, start, prefix) {
        return Some(items);
    }
    let separator = call::tokens_before(root, start).next()?;
    if separator.kind() == "::" {
        let (_, key) = model
            .enum_shorthands
            .iter()
            .find(|(at, _)| *at == separator.start_byte())?;
        return Some(
            model
                .enum_variants
                .get(key)?
                .iter()
                .filter(|variant| variant.name.as_str().starts_with(prefix))
                .map(|variant| Completion {
                    name: variant.name.to_string().into(),
                    signature: format!(
                        "{}::{}",
                        key.name,
                        variant.signature.trim_start_matches('.')
                    )
                    .into(),
                    kind: SymbolKind::Enum,
                    edit: None,
                })
                .collect(),
        );
    }
    if !matches!(separator.kind(), "(" | ",") {
        return None;
    }
    let mut arguments = separator.parent()?;
    while arguments.is_error() {
        arguments = arguments.parent()?;
    }
    if arguments.kind() != "pattern_arguments" {
        return None;
    }

    let fields = model
        .pattern_fields
        .iter()
        .find(|fields| fields.offset == arguments.start_byte())?;
    let labels = &fields.labels;
    let mut first = 0;
    let mut last = labels.len();
    let mut cursor = arguments.walk();
    for argument in arguments.named_children(&mut cursor) {
        let Some(label) = argument.child_by_field_name("label") else {
            continue;
        };
        let Some(name) = source.get(label.byte_range()) else {
            continue;
        };
        let Some(index) = labels.iter().position(|(known, _)| *known == name) else {
            continue;
        };
        if label.start_byte() < start {
            first = first.max(index + 1);
        } else if label.start_byte() > start {
            last = last.min(index);
        }
    }
    let end = offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
    let has_colon = separator_follows(&source[end..]);
    Some(
        labels
            .get(first..last)
            .unwrap_or_default()
            .iter()
            .filter(|(name, _)| name.as_str().starts_with(prefix))
            .map(|(name, signature)| Completion {
                name: name.to_string().into(),
                signature: signature.clone().into(),
                kind: SymbolKind::ArgumentLabel,
                edit: Some(CompletionEdit {
                    range: start..end,
                    replacement: if has_colon {
                        name.to_string()
                    } else {
                        format!("{name}:")
                    },
                    snippet: None,
                }),
            })
            .collect(),
    )
}

fn complete_match<'a>(
    root: Node<'_>,
    source: &str,
    offset: usize,
    model: &SemanticModel,
    start: usize,
    prefix: &str,
) -> Option<Vec<Completion<'a>>> {
    let mut tokens = call::tokens_before(root, start);
    let token = tokens.next()?;
    let dot = (token.kind() == ".").then(|| token.start_byte());
    let separator = if dot.is_some() { tokens.next()? } else { token };
    let parent = separator.parent()?;
    if !matches!(separator.kind(), "{" | ",") || parent.kind() != "match_expression" {
        return None;
    }
    let patterns = model
        .match_patterns
        .iter()
        .find(|site| site.offset == parent.start_byte())?;
    let (_, candidates) = patterns
        .slots
        .iter()
        .rev()
        .find(|(after, _)| *after <= separator.start_byte())?;
    let end = symbol::identifier_end(source, offset);
    let has_arguments = source[end..].trim_start().starts_with('(');
    let mut items = Vec::new();
    for item in candidates {
        let suffix = item.name.strip_prefix('.');
        let filter = item
            .variant
            .as_ref()
            .map_or(item.name.as_str(), |name| name.as_str());
        if (dot.is_some() && item.variant.is_none()) || !filter.starts_with(prefix) {
            continue;
        }
        let (name, replacement, from) = match (dot, suffix) {
            (Some(_), Some(suffix)) => (
                suffix.to_owned(),
                if has_arguments {
                    suffix
                } else {
                    &item.signature[1..]
                },
                start,
            ),
            _ => (
                item.name.clone(),
                if has_arguments {
                    item.name.as_str()
                } else {
                    item.signature.as_str()
                },
                dot.unwrap_or(start),
            ),
        };
        items.push(Completion {
            name: name.into(),
            signature: item.signature.clone().into(),
            kind: item.kind,
            edit: Some(CompletionEdit {
                range: from..end,
                replacement: replacement.to_owned(),
                snippet: None,
            }),
        });
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use crate::test_support::Analyzed;
    use indoc::formatdoc;

    #[test]
    fn completes_uncovered_union_patterns_and_qualifies_ambiguous_variants() {
        for (query, expected) in [
            ("¦", &["A::Shared", "B::Shared", ".Beta", "_"][..]),
            (".¦", &["A::Shared", "B::Shared", "Beta"]),
            (".B¦", &["Beta"]),
        ] {
            let marked = formatdoc! {r#"
                enum A {{ Shared, Alpha }}
                enum B {{ Shared, Beta }}
                function example(_ value: A | B) -> Int {{
                    match value {{
                        .Alpha -> 1,
                        {query}
                    }}
                }}
            "#};
            let offset = marked.find('¦').unwrap();
            let analyzed = Analyzed::source(&marked.replace('¦', ""));
            let items = analyzed.completions(offset);
            assert_eq!(
                items
                    .iter()
                    .map(|item| item.name.as_ref())
                    .collect::<Vec<_>>(),
                expected
            );
            if query == ".¦" {
                let edit = items[0].edit.as_ref().unwrap();
                assert_eq!(edit.range, offset - 1..offset);
                assert_eq!(edit.replacement, "A::Shared");
            }
        }
    }

    #[test]
    fn completes_variants_and_labels_in_recovered_match_arms() {
        for (arm, expected) in [
            (".¦", &["Started", "Moved"][..]),
            ("Event::¦", &["Started", "Moved"]),
            (".Mo¦", &["Moved"]),
            (".Moved(¦", &["x", "y"]),
            (".Moved(x: _, ¦", &["y"]),
            (".Moved(¦, y: _) -> 0", &["x"]),
            (".Moved(x: _, y: _, ¦", &[]),
        ] {
            let marked = formatdoc! {r#"
                enum Event {{ Started, Moved {{ x: Int, y: Int }} }}
                function example(_ event: Event) -> Int {{
                    match event {{
                        {arm}
                    }}
                }}
            "#};
            let offset = marked.find('¦').unwrap();
            let analyzed = Analyzed::source(&marked.replace('¦', ""));
            let completions = analyzed.completions(offset);
            let names: Vec<_> = completions.iter().map(|item| item.name.as_ref()).collect();
            assert_eq!(names, expected, "{arm}");
        }
    }
}
