use nieve_base::Name;
use std::{borrow::Cow, collections::HashSet, ops::Range};

use tree_sitter::Node;

use super::{Completion, CompletionEdit};
use super::{call, contextual_call};
use crate::semantic::{SemanticModel, SymbolKind};

pub(super) fn complete<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    prefix: &str,
    functions: &[call::Callable<'_, 'a>],
    semantic: &SemanticModel,
) -> Vec<Completion<'a>> {
    let start = offset - prefix.len();
    let mut tokens = call::tokens_before(root, start).peekable();
    if !matches!(
        tokens.peek().map(|token| token.kind()),
        Some("(" | "," | "\\(")
    ) {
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
    let range = start..label_end(source, offset);

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    if let Some(signatures) = contextual_call::candidates(semantic, source, callee) {
        for signature in signatures {
            for slot in contextual_call::available_parameters(signature, &labels[..index]) {
                let parameter = &signature.parameters[slot];
                if let Some(name) = parameter.label
                    && name.as_str().starts_with(prefix)
                    && seen.insert(name)
                {
                    items.push(item(
                        name.to_string(),
                        parameter.signature.clone(),
                        source,
                        range.clone(),
                    ));
                }
            }
        }
        return items;
    }
    for declaration in call::applicable_callees(functions, source, callee, index, &labels) {
        let definition = declaration.source;
        let Some(parameters) = declaration.node.child_by_field_name("parameters") else {
            continue;
        };
        let Some(parameter) = call::parameter_at(parameters, index) else {
            continue;
        };
        let Some(label) = call::external_label(parameter, definition) else {
            continue;
        };
        let Some(name) = definition.get(label.byte_range()) else {
            continue;
        };
        if !name.starts_with(prefix) || !seen.insert(Name::new(name)) {
            continue;
        }
        let Some(signature) = definition.get(parameter.byte_range()) else {
            continue;
        };
        items.push(item(name, signature, source, range.clone()));
    }
    items
}

pub(super) fn label_end(source: &str, offset: usize) -> usize {
    offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count()
}

pub(super) fn item<'a>(
    name: impl Into<Cow<'a, str>>,
    signature: impl Into<Cow<'a, str>>,
    source: &str,
    range: Range<usize>,
) -> Completion<'a> {
    let name = name.into();
    let replacement = if separator_follows(&source[range.end..]) {
        name.to_string()
    } else {
        format!("{name}: ")
    };
    Completion {
        name,
        signature: signature.into(),
        kind: SymbolKind::ArgumentLabel,
        edit: Some(CompletionEdit {
            range,
            replacement,
            snippet: None,
        }),
    }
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
    use crate::SymbolKind;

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
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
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
        let analyzed = crate::test_support::Analyzed::source(&source);
        let mut labels: Vec<_> = analyzed
            .completions(offset)
            .into_iter()
            .filter(|item| matches!(item.kind, SymbolKind::ArgumentLabel))
            .map(|item| item.name)
            .collect();
        labels.sort_unstable();
        assert_eq!(labels, ["left", "right"]);
    }

    #[test]
    fn skips_positional_parameters_declared_in_other_files() {
        use indoc::indoc;

        let marked = indoc! {"
            #![scope::import(money, types: [Money])]

            function total(_ price: Money, _ shipping: Money) -> Money {
                add(price, ¦shipping)
            }
        "};
        let offset = marked.find('¦').unwrap();
        let main = marked.replace('¦', "");
        let analyzed = crate::test_support::Analyzed::package(
            &[
                ("/shop/package.nv", "#![project::package(shop)]"),
                ("/shop/src/main.nv", &main),
                (
                    "/shop/src/money.nv",
                    indoc! {"
                        pub struct Money { cents: Int }
                        pub impl nv::op::add for Money {
                            function add(self, _ rhs: Money) -> Money { self }
                        }
                    "},
                ),
            ],
            "/shop",
        );
        let file = analyzed.file("src/main.nv");
        let labels: Vec<_> = analyzed
            .analysis()
            .completions(&analyzed.sources(), file, offset)
            .into_iter()
            .filter(|item| matches!(item.kind, SymbolKind::ArgumentLabel))
            .map(|item| item.name)
            .collect();
        assert!(labels.is_empty(), "{labels:?}");
    }

    #[test]
    fn completes_labels_for_enum_record_variants() {
        let cases = [
            ("Event::Moved(¦)", &["x", "y"][..]),
            ("Event::Moved(x¦)", &["x"]),
            ("Event::Moved(x: 0, ¦)", &["y"]),
            ("Event::Moved(y: 1, ¦)", &["x"]),
            ("Event::Moved(x: 0, y: 1, ¦)", &[]),
            (".Moved(¦)", &["x", "y"]),
            (".Moved(x: 0, ¦)", &["y"]),
        ];
        for (body, expected) in cases {
            let marked = format!(
                "enum Event {{ Moved {{ x: Int, y: Int }}, }}\n\
                 function sample() -> Event {{ {body} }}"
            );
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let mut labels: Vec<_> = analyzed
                .completions(offset)
                .into_iter()
                .filter(|item| matches!(item.kind, SymbolKind::ArgumentLabel))
                .map(|item| item.name.to_string())
                .collect();
            labels.sort_unstable();
            let mut expected = expected.to_vec();
            expected.sort_unstable();
            assert_eq!(labels, expected, "{body}");
        }
    }
}
