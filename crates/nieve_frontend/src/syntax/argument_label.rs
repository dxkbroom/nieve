use std::collections::HashSet;

use tree_sitter::Node;

use super::symbol::{Completion, CompletionEdit};
use super::{call, contextual_call};
use crate::semantic::{SemanticModel, SymbolKind};

pub(super) fn complete<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    prefix: &str,
    functions: &[call::Callable<'_, 'a>],
    semantic: &SemanticModel<'a>,
) -> Vec<Completion<'a>> {
    let start = offset - prefix.len();
    let mut tokens = call::tokens_before(root, start).peekable();
    if !matches!(tokens.peek().map(|token| token.kind()), Some("(" | ",")) {
        return Vec::new();
    }
    let Some((callee, index, mut labels)) = call::argument_context(tokens, source, start) else {
        return Vec::new();
    };
    if call::is_local(semantic, source, callee) {
        return Vec::new();
    }
    // The user is still typing this slot's label; don't filter on a partial prefix.
    if let Some(label) = labels.get_mut(index) {
        *label = None;
    }
    let end = offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
    let colon_ready = separator_follows(&source[end..]);

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    if let Some(signatures) = contextual_call::candidates(semantic, source, callee) {
        for signature in signatures {
            for slot in contextual_call::available_parameters(signature, &labels[..index]) {
                let parameter = &signature.parameters[slot];
                if let Some(name) = parameter.label
                    && name.starts_with(prefix)
                    && seen.insert(name)
                {
                    items.push(Completion {
                        name: name.into(),
                        signature: parameter.signature.clone().into(),
                        kind: SymbolKind::ArgumentLabel,
                        edit: Some(CompletionEdit {
                            range: start..end,
                            replacement: if colon_ready {
                                name.to_owned()
                            } else {
                                format!("{name}: ")
                            },
                        }),
                    });
                }
            }
        }
        return items;
    }
    for declaration in call::applicable_callees(functions, source, callee, index, &labels) {
        let source = declaration.source;
        let Some(parameters) = declaration.node.child_by_field_name("parameters") else {
            continue;
        };
        let Some(parameter) = call::parameter_at(parameters, index) else {
            continue;
        };
        let Some(label) = call::external_label(parameter, source) else {
            continue;
        };
        let Some(name) = source.get(label.byte_range()) else {
            continue;
        };
        if !name.starts_with(prefix) || !seen.insert(name) {
            continue;
        }
        let replacement = if colon_ready {
            name.to_owned()
        } else {
            format!("{name}: ")
        };
        let Some(signature) = source.get(parameter.byte_range()) else {
            continue;
        };
        items.push(Completion {
            name: name.into(),
            signature: signature.into(),
            kind: SymbolKind::ArgumentLabel,
            edit: Some(CompletionEdit {
                range: start..end,
                replacement,
            }),
        });
    }
    items
}

pub(super) fn separator_follows(mut rest: &str) -> bool {
    loop {
        let next = rest.trim_start();
        let Some(comment) = next.strip_prefix("//") else {
            return next.starts_with(':');
        };
        let Some((_, after_comment)) = comment.split_once('\n') else {
            return false;
        };
        rest = after_comment;
    }
}

#[cfg(test)]
mod tests {
    use crate::{SymbolKind, parse};

    #[test]
    fn completes_labels_in_recovered_calls_without_changing_other_arguments() {
        let cases = [
            ("choose(¦", Some(("value", "value: ", ""))),
            ("choose(va¦", Some(("value", "value: ", "va"))),
            ("choose(va¦lue: 42)", Some(("value", "value", "value"))),
            (
                "choose(va¦lue // label\n    : 42)",
                Some(("value", "value", "value")),
            ),
            ("choose(va¦l, 42)", Some(("value", "value: ", "val"))),
            (
                "choose(value: choose(1, 2), la¦",
                Some(("last", "last: ", "la")),
            ),
            ("choose(value: choose(va¦", Some(("value", "value: ", "va"))),
            (
                "choose(// comment\n    va¦",
                Some(("value", "value: ", "va")),
            ),
            ("choose(value: va¦", None),
            ("choose(value: 1, last: 2, ¦", None),
            ("positional(¦", None),
            ("choose(// va¦", None),
        ];
        for (body, expected) in cases {
            let marked = format!(
                "function choose(value input: Int, last: Int) -> Int {{ input }}\n\
                 function positional(_ input: Int) -> Int {{ input }}\n\
                 function main() -> Int {{\n    {body}"
            );
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let parsed = parse(&source).unwrap();
            let items = parsed.completions(&source, offset);
            let label = items
                .iter()
                .find(|item| matches!(item.kind, SymbolKind::ArgumentLabel));
            let actual = label.map(|item| {
                let edit = item.edit.as_ref().unwrap();
                (
                    item.name.as_ref(),
                    edit.replacement.as_str(),
                    &source[edit.range.clone()],
                )
            });
            assert_eq!(actual, expected, "{body}");
        }
    }

    #[test]
    fn completes_labels_across_overloads() {
        let source = "\
function choose(left: Int) -> Int { left }
function choose(right: Int) -> Int { right }
function main() -> Int {
    choose(¦
";
        let offset = source.find('¦').unwrap();
        let source = source.replace('¦', "");
        let parsed = parse(&source).unwrap();
        let mut labels: Vec<_> = parsed
            .completions(&source, offset)
            .into_iter()
            .filter(|item| matches!(item.kind, SymbolKind::ArgumentLabel))
            .map(|item| item.name)
            .collect();
        labels.sort_unstable();
        assert_eq!(labels, ["left", "right"]);
    }
}
