//! Completion at a declared attribute's argument slots.

use std::{borrow::Cow, collections::BTreeMap, ops::Range};

use tree_sitter::Node;

use crate::semantic::{
    AttributeParameterCompletion, AttributeTarget, PackageScope, ReferenceKind, SemanticModel, Type,
};

use super::{Completion, CompletionEdit, SymbolKind, argument_label, call};

pub(crate) fn complete<'a, 'db>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    file: usize,
    target: Option<AttributeTarget>,
    context: impl FnOnce() -> (&'db SemanticModel, &'db PackageScope),
) -> Option<Vec<Completion<'a>>> {
    let before = source.get(..offset)?;
    let start = prefix_start(before);
    let finish = source.len() - source[offset..].trim_start_matches(segment_character).len();
    let prefix = &source[start..offset];
    let (path, index, labels) =
        call::argument_context_for(call::tokens_before(root, start), source, start, |callee| {
            callee.kind() == "module_path"
        })?;
    let annotation = path
        .parent()
        .filter(|node| matches!(node.kind(), "annotation" | "inner_annotation"))?;
    let name = crate::semantic::normalize(source.get(path.byte_range())?);
    let (model, scope) = context();
    let mut items = BTreeMap::new();
    let preceding = preceding_arguments(annotation, start);
    let mut found = false;
    for declaration in model
        .visible_attributes
        .iter()
        .filter(|entry| entry.name == name && target.is_none_or(|target| entry.allows(target)))
    {
        let Some((slots, available)) = slots(&declaration.parameters, &labels[..index]) else {
            continue;
        };
        found = true;
        for parameter in &declaration.parameters[available..] {
            let requested_label = labels.get(index).copied().flatten();
            if let Some(label) = parameter.label
                && requested_label.is_none()
            {
                if label.as_str().starts_with(prefix) {
                    let signature = parameter
                        .ty
                        .as_ref()
                        .map_or_else(|| label.to_string(), |ty| format!("{label}: {ty}"));
                    let range = start..finish;
                    let mut item =
                        argument_label::item(label.to_string(), signature, source, range.clone());
                    if matches!(
                        parameter.ty,
                        Some(Type::Applied(crate::semantic::Primitive::Vec, _))
                    ) && !argument_label::separator_follows(&source[range.end..])
                        && let Some(edit) = &mut item.edit
                    {
                        edit.replacement.push('[');
                    }
                    items.entry(item.name.to_string()).or_insert(item);
                }
            } else if parameter.label.as_ref().map(|label| label.as_str()) == requested_label
                && let Some(expected) = &parameter.ty
            {
                let within = parameter.within.and_then(|slot| {
                    let index = slots.iter().position(|&previous| previous == slot)?;
                    let value = preceding.get(index)?.child_by_field_name("value")?;
                    source.get(value.byte_range())
                });
                if parameter.within.is_some() && within.is_none() {
                    break;
                }
                let names = if matches!(expected, Type::EntityRef(ReferenceKind::Parameter, _)) {
                    parameter_names(annotation, source)
                } else {
                    scope.reference_completions(model, file, expected, within)
                };
                for (name, kind) in names {
                    if let Some(item) = value_item(
                        &name,
                        kind,
                        prefix,
                        start..finish,
                        offset,
                        &source[finish..],
                    ) {
                        items.entry(item.name.to_string()).or_insert(item);
                    }
                }
                break;
            }
            if !parameter.has_default {
                // Overloads distinguish required labels. Later slots are only available after
                // the parameter in this slot has been supplied.
                break;
            }
        }
    }
    found.then(|| items.into_values().collect())
}

fn slots(
    parameters: &[AttributeParameterCompletion],
    labels: &[Option<&str>],
) -> Option<(Vec<usize>, usize)> {
    let mut slot = 0;
    let mut used = Vec::new();
    for label in labels {
        while parameters
            .get(slot)?
            .label
            .as_ref()
            .map(|name| name.as_str())
            != *label
        {
            if !parameters[slot].has_default {
                return None;
            }
            slot += 1;
        }
        used.push(slot);
        slot += 1;
    }
    Some((used, slot))
}

fn preceding_arguments(annotation: Node<'_>, offset: usize) -> Vec<Node<'_>> {
    let Some(container) = annotation.child_by_field_name("arguments").or_else(|| {
        annotation
            .next_named_sibling()
            .filter(|node| node.is_error())
    }) else {
        return Vec::new();
    };
    let mut cursor = container.walk();
    container
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "argument" && child.end_byte() <= offset)
        .collect()
}

fn parameter_names(mut node: Node<'_>, source: &str) -> Vec<(String, SymbolKind)> {
    loop {
        if let Some(parameters) = node.child_by_field_name("parameters") {
            let mut cursor = parameters.walk();
            return parameters
                .named_children(&mut cursor)
                .filter_map(|parameter| parameter.child_by_field_name("binding"))
                .filter_map(|binding| source.get(binding.byte_range()))
                .map(|binding| (binding.to_owned(), SymbolKind::Parameter))
                .collect();
        }
        let Some(parent) = node.parent() else {
            return Vec::new();
        };
        node = parent;
    }
}

fn value_item<'a>(
    candidate: &str,
    kind: SymbolKind,
    prefix: &str,
    range: Range<usize>,
    offset: usize,
    after: &str,
) -> Option<Completion<'a>> {
    let normalized = crate::semantic::normalize(prefix);
    let (name, replacement, range) = if candidate.starts_with('.') {
        let name = candidate.strip_prefix('.')?;
        let prefix = prefix.strip_prefix('.')?;
        let range = range.start + 1..range.end;
        (name.starts_with(prefix).then_some(name)?, name, range)
    } else if kind == SymbolKind::Module {
        let (parent, segment) = normalized.rsplit_once("::").unwrap_or(("", &normalized));
        let rest = if parent.is_empty() {
            candidate
        } else {
            candidate.strip_prefix(parent)?.strip_prefix("::")?
        };
        let name = rest
            .split_once("::")
            .map_or(rest, |(component, _)| &rest[..component.len() + 2]);
        let replacement = if after.trim_start().starts_with("::") {
            name.trim_end_matches("::")
        } else {
            name
        };
        (
            name.starts_with(segment).then_some(name)?,
            replacement,
            offset - segment.len()..range.end,
        )
    } else {
        (
            candidate.starts_with(&normalized).then_some(candidate)?,
            candidate,
            range,
        )
    };
    Some(Completion {
        name: Cow::Owned(name.to_owned()),
        signature: Cow::Owned(candidate.to_owned()),
        kind: if kind == SymbolKind::Module {
            kind
        } else {
            SymbolKind::Reference
        },
        edit: Some(CompletionEdit {
            range,
            replacement: replacement.to_owned(),
            snippet: None,
        }),
    })
}

fn prefix_start(before: &str) -> usize {
    let mut start = before.trim_end_matches(segment_character).len();
    while let Some(left) = before[..start].trim_end().strip_suffix("::") {
        let left = left.trim_end();
        let next = left.trim_end_matches(segment_character).len();
        if next == left.len() {
            break;
        }
        start = next;
    }
    start
}

fn segment_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.')
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    #[test]
    fn offers_declared_contract_cases_and_resolves_the_callback_parameter() {
        let source = indoc! {r#"
            #[contract::calls_in_place(action, count: .ExactlyOnce)]
            function run(_ action: function() -> Unit) -> Unit { action() }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );

        let case = source.find(".ExactlyOnce").unwrap();
        let items = analyzed.completions(case + 1);
        let expected = ["ExactlyOnce", "AtMostOnce", "AtLeastOnce", "Unknown"];
        assert_eq!(items.len(), expected.len());
        for name in expected {
            assert!(
                items
                    .iter()
                    .any(|item| item.name == name && item.signature == format!(".{name}")),
                "{name}"
            );
        }
        let parameter = analyzed
            .symbol_at(source.find("(action,").unwrap() + 1)
            .unwrap();
        assert_eq!(
            parameter.definition.start,
            source.find("_ action:").unwrap() + 2
        );
    }

    #[test]
    fn contract_checking_follows_a_renamed_label_and_enum_case() {
        let source = indoc! {r#"
            #[contract::calls_in_place(action, uses: .Once)]
            function run(_ action: function() -> Unit) -> Unit { action() }
        "#};
        let mut analyzed = Analyzed::source(source);
        assert!(!analyzed.diagnostics().is_empty());
        analyzed.edit_bundled(|text| {
            if text.contains("contract_call_count") {
                text.replace("ExactlyOnce", "Once")
                    .replace("count: CallCount", "uses: CallCount")
            } else {
                text.to_owned()
            }
        });
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
    }

    #[test]
    fn completes_a_user_attribute_reference_in_the_selected_namespace() {
        let source = indoc! {r#"
            attribute uses(_ source: ModuleRef, #[refs::within(source)] types: Vec<TypeRef>);

            struct Outside {}

            #[uses(schema, types: [])]
            function main() -> Int { 1 }
        "#};
        let catalog = indoc! {r#"
            pub struct Entry {}
            pub function create() -> Int { 1 }
            struct Private {}
        "#};
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                ("/app/src/main.nv", source),
                ("/app/src/schema.nv", catalog),
            ],
            "/app",
        );
        let offset = source.find("types: []").unwrap() + "types: [".len();
        let items = analyzed.completions(offset);
        assert_eq!(
            items
                .iter()
                .map(|item| item.name.as_ref())
                .collect::<Vec<_>>(),
            ["Entry"]
        );
    }

    #[test]
    fn completes_unfinished_imports_and_filters_private_members() {
        let cases = [
            ("#![s", "scope::import", "scope::import(, members: )]"),
            ("#![scope::import(net", "network::", "network::"),
            ("#![ scope :: import ( network :: p", "ports", "ports"),
            (
                "#![scope::import(network::ports, m",
                "members",
                "members: [",
            ),
            (
                "#![scope::import(network::ports, members: [ht",
                "https_port",
                "https_port",
            ),
            (
                "#![scope::import(network::ports, types: [C",
                "Color",
                "Color",
            ),
        ];
        let exports = indoc! {r#"
                pub function https_port() -> Int { 443 }
                function private_port() -> Int { 80 }
                pub enum Color {
                    Red,
                }
                enum Hidden {
                    Secret,
                }"#};
        for (input, label, replacement) in cases {
            let analyzed = Analyzed::package(
                &[
                    ("/app/package.nv", "#![project::package(app)]"),
                    ("/app/src/main.nv", input),
                    ("/app/src/network/ports.nv", exports),
                ],
                "/app",
            );
            let items = analyzed.completions(input.len());
            let item = items
                .iter()
                .find(|item| item.name == label)
                .unwrap_or_else(|| {
                    panic!(
                        "{input}: {:?}",
                        items.iter().map(|item| &item.name).collect::<Vec<_>>()
                    )
                });
            assert_eq!(
                item.edit.as_ref().unwrap().replacement,
                replacement,
                "{input}"
            );
            assert!(
                !items
                    .iter()
                    .any(|item| matches!(item.name.as_ref(), "private_port" | "Hidden"))
            );
        }
    }
}
