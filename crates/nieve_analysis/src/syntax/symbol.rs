use std::collections::HashSet;

use tree_sitter::Node;

use super::Completion;
use super::{argument_label, call};
use crate::semantic::{SemanticModel, Symbol, SymbolKind};

pub(super) fn completions<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    semantic: &SemanticModel,
    callables: &[call::Callable<'_, 'a>],
) -> Vec<Completion<'a>> {
    let Some(before) = source.get(..offset) else {
        return Vec::new();
    };
    if let Some(probe) = offset.checked_sub(1)
        && root
            .descendant_for_byte_range(probe, offset)
            .is_some_and(|node| node.kind() == "comment")
    {
        return Vec::new();
    }
    let prefix = before
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default();
    if let Some(base) = before[..before.len() - prefix.len()]
        .trim_end()
        .strip_suffix('.')
    {
        let end = before[..before.len() - prefix.len()]
            .rfind('.')
            .unwrap_or_else(|| base.trim_end().len());
        let fields = semantic
            .record_expressions
            .iter()
            .rev()
            .find(|(offset, _)| *offset == end)
            .map_or_else(Vec::new, |(_, key)| {
                let fields =
                    semantic
                        .fields
                        .get(key)
                        .into_iter()
                        .flatten()
                        .map(|field| Completion {
                            name: field.name.to_string().into(),
                            signature: field.signature.clone().into(),
                            kind: SymbolKind::Field,
                            edit: None,
                        });
                let methods = semantic
                    .methods
                    .get(key)
                    .into_iter()
                    .flatten()
                    .map(|method| Completion {
                        name: method.name.to_string().into(),
                        signature: method.signature.clone().into(),
                        kind: SymbolKind::Function,
                        edit: None,
                    });
                fields
                    .chain(methods)
                    .filter(|item| item.name.starts_with(prefix))
                    .collect()
            });
        if !fields.is_empty() {
            return fields;
        }
        return semantic
            .enum_shorthands
            .iter()
            .rev()
            .find(|(offset, _)| *offset == end)
            .map_or_else(Vec::new, |(_, key)| {
                semantic
                    .enum_variants
                    .get(key)
                    .into_iter()
                    .flatten()
                    .filter(|(name, _)| name.as_str().starts_with(prefix))
                    .map(|(name, signature)| Completion {
                        name: name.to_string().into(),
                        signature: signature.clone().into(),
                        kind: SymbolKind::Enum,
                        edit: None,
                    })
                    .collect()
            });
    }

    let mut items = argument_label::complete(root, source, offset, prefix, callables, semantic);
    items.extend(
        semantic
            .operations
            .iter()
            .filter(|name| name.as_str().starts_with(prefix))
            .map(|name| Completion {
                name: name.to_string().into(),
                signature: format!("operation {name}").into(),
                kind: SymbolKind::Operation,
                edit: None,
            }),
    );
    items.extend(
        semantic
            .local_symbols_at(offset)
            .filter_map(|symbol| candidate(symbol, prefix, source)),
    );
    if let Some(parameters) = parameter_scope(root, offset) {
        let mut cursor = parameters.walk();
        items.extend(
            parameters
                .named_children(&mut cursor)
                .filter(|parameter| parameter.end_byte() <= offset)
                .filter_map(|node| parameter_symbol(node, source))
                .filter_map(|symbol| candidate(symbol, prefix, source)),
        );
    }
    items.extend(
        semantic
            .constant_symbols()
            .filter_map(|symbol| candidate(symbol, prefix, source)),
    );
    let mut cursor = root.walk();
    items.extend(
        root.named_children(&mut cursor)
            .filter(|node| node.kind() == "struct_declaration")
            .filter_map(|node| struct_candidate(node, prefix, source)),
    );
    items.extend(callables.iter().filter_map(|function| {
        let symbol = function_symbol(function.node, function.source)?;
        candidate(symbol, prefix, function.source)
    }));
    let mut seen = HashSet::new();
    items.retain(|item| {
        matches!(item.kind, SymbolKind::ArgumentLabel) || seen.insert(item.name.clone())
    });
    items
}

fn parameter_scope(root: Node<'_>, offset: usize) -> Option<Node<'_>> {
    let mut node = root.descendant_for_byte_range(offset.checked_sub(1)?, offset)?;
    while !matches!(
        node.kind(),
        "function_declaration" | "initializer_declaration"
    ) {
        node = node.parent()?;
    }
    let parameters = node.child_by_field_name("parameters")?;
    let in_body = node
        .child_by_field_name("body")
        .is_some_and(|body| body.start_byte() < offset && offset <= body.end_byte());
    (in_body || parameters.byte_range().contains(&offset)).then_some(parameters)
}

pub(super) fn struct_candidate<'a>(
    record: Node<'_>,
    prefix: &str,
    source: &'a str,
) -> Option<Completion<'a>> {
    let name = source.get(record.child_by_field_name("name")?.byte_range())?;
    (!name.is_empty() && name.starts_with(prefix)).then(|| Completion {
        name: name.into(),
        signature: format!("struct {name}").into(),
        kind: SymbolKind::Struct,
        edit: None,
    })
}
fn candidate<'a>(symbol: Symbol, prefix: &str, source: &'a str) -> Option<Completion<'a>> {
    let name = source.get(symbol.definition)?;
    (!name.is_empty() && name.starts_with(prefix)).then_some(Completion {
        name: name.into(),
        signature: symbol.signature,
        kind: symbol.kind,
        edit: None,
    })
}

fn function_symbol(function: Node<'_>, source: &str) -> Option<Symbol> {
    let name = function.child_by_field_name("name")?;
    Some(Symbol {
        documentation: None,
        origin: None,
        signature: call::signature(function, source)?.to_owned().into(),
        definition: name.byte_range(),
        kind: SymbolKind::Function,
    })
}

fn parameter_symbol(parameter: Node<'_>, source: &str) -> Option<Symbol> {
    Some(Symbol {
        documentation: None,
        origin: None,
        signature: source.get(parameter.byte_range())?.to_owned().into(),
        definition: parameter.child_by_field_name("binding")?.byte_range(),
        kind: SymbolKind::Parameter,
    })
}
