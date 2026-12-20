use std::collections::HashSet;

use tree_sitter::Node;

use super::Completion;
use super::{CompletionEdit, argument_label, call};
use crate::semantic::{ItemKey, SemanticModel, Symbol, SymbolKind};

pub(super) fn exclusive_completions<'a>(
    root: Node<'_>,
    source: &str,
    offset: usize,
    semantic: &SemanticModel,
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
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()?;
    let start = offset - prefix.len();
    if let Some(jump) = call::tokens_before(root, start).next()
        && matches!(jump.kind(), "break" | "continue")
        && source[jump.end_byte()..start]
            .chars()
            .all(|c| matches!(c, ' ' | '\t'))
        && jump.end_byte() < start
        && let Some((_, labels)) = semantic
            .jump_labels
            .iter()
            .find(|(at, _)| *at == jump.start_byte())
    {
        return Some(
            labels
                .iter()
                .filter(|label| label.as_str().starts_with(prefix))
                .map(|label| Completion {
                    name: label.to_string().into(),
                    signature: format!("loop label {label}").into(),
                    kind: SymbolKind::Reference,
                    edit: Some(CompletionEdit {
                        range: start..identifier_end(source, offset),
                        replacement: label.to_string(),
                        snippet: None,
                    }),
                })
                .collect(),
        );
    }
    effect_projection_completions(before, start, prefix, semantic)
}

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
            .is_some_and(|node| matches!(node.kind(), "comment" | "doc_comment_line"))
    {
        return Vec::new();
    }
    let prefix = before
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default();
    let prefix_start = offset - prefix.len();
    if let Some(base) = before[..prefix_start].trim_end().strip_suffix('.') {
        let end = before[..prefix_start]
            .rfind('.')
            .unwrap_or_else(|| base.trim_end().len());
        let mut fields = semantic
            .record_expressions
            .iter()
            .rev()
            .find(|record| record.offset == end)
            .map_or_else(Vec::new, |record| {
                let fields = record
                    .specialized_fields
                    .as_ref()
                    .or_else(|| semantic.fields.get(&record.key))
                    .into_iter()
                    .flatten()
                    .map(|field| Completion {
                        name: field.name.to_string().into(),
                        signature: field.signature.clone().into(),
                        kind: SymbolKind::Field,
                        edit: None,
                    });
                let methods =
                    semantic
                        .methods
                        .get(&record.key)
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
        if let Some((_, methods)) = semantic
            .member_methods
            .iter()
            .rev()
            .find(|(at, _)| *at == end)
        {
            for method in methods
                .iter()
                .filter(|method| method.name.as_str().starts_with(prefix))
            {
                if !fields.iter().any(|item| item.name == method.name.as_str()) {
                    fields.push(Completion {
                        name: method.name.to_string().into(),
                        signature: method.signature.clone().into(),
                        kind: SymbolKind::Function,
                        edit: None,
                    });
                }
            }
        }
        if !fields.is_empty() {
            return fields;
        }
        return enum_variant_completions(root, source, offset, end, prefix_start, prefix, semantic);
    }
    if let Some(items) =
        qualified_enum_variants(before, source, offset, prefix_start, prefix, semantic)
    {
        return items;
    }
    // Type slots (`->`, `throws`, …) — offering callables here is noise, not help.
    if in_type_slot(root, before, prefix_start) {
        return type_slot_completions(root, source, offset, prefix, semantic);
    }

    let mut items = Vec::new();
    items.extend(expected_shorthand_completions(
        root,
        source,
        offset,
        prefix_start,
        prefix,
        semantic,
    ));
    items.extend(argument_label::complete(
        root, source, offset, prefix, callables, semantic,
    ));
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
    let scope_offset = call::tokens_before(root, prefix_start)
        .next()
        .filter(|token| {
            token.kind() == "->"
                && token
                    .parent()
                    .is_some_and(|parent| parent.kind() == "match_arm")
        })
        .map_or(prefix_start, |arrow| arrow.start_byte());
    items.extend(
        semantic
            .local_symbols_at(scope_offset)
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
    let mut cursor = root.walk();
    items.extend(
        root.named_children(&mut cursor)
            .filter(|node| node.kind() == "enum_declaration")
            .filter_map(|node| enum_candidate(node, prefix, source)),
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

fn in_type_slot(root: Node<'_>, before: &str, prefix_start: usize) -> bool {
    let Some(before) = before.get(..prefix_start).map(str::trim_end) else {
        return false;
    };
    let in_type = std::iter::successors(
        root.descendant_for_byte_range(prefix_start, prefix_start.saturating_add(1)),
        Node::parent,
    )
    .any(|node| node.kind() == "type_name");
    in_type || in_return_type_position(root, before) || in_throws_type_position(before)
}

fn in_return_type_position(root: Node<'_>, before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or(before);
    let Some(arrow_at) = line.rfind("->") else {
        return false;
    };
    let arrow_start = before.len() - line.len() + arrow_at;
    let Some(arrow) = root.descendant_for_byte_range(arrow_start, arrow_start + 2) else {
        return false;
    };
    if arrow.kind() != "->"
        || arrow
            .parent()
            .is_some_and(|parent| matches!(parent.kind(), "match_arm" | "lambda_expression"))
    {
        return false;
    }
    let after = &line[arrow_at + 2..];
    if after.is_empty() {
        return true;
    }
    let after = match find_throws_keyword(after) {
        Some(throws_at) => &after[..throws_at],
        None => after,
    };
    let after = after.trim_end();
    !after.is_empty() && type_name_fragment(after)
}

fn in_throws_type_position(before: &str) -> bool {
    if after_throws_keyword(before) {
        return true;
    }
    let line = before.rsplit('\n').next().unwrap_or(before);
    let Some(throws_at) = find_throws_keyword(line) else {
        return false;
    };
    type_name_fragment(line[throws_at + "throws".len()..].trim_start())
        || line[throws_at + "throws".len()..]
            .chars()
            .all(char::is_whitespace)
}

fn after_throws_keyword(before: &str) -> bool {
    let Some(rest) = before.strip_suffix("throws") else {
        return false;
    };
    rest.is_empty()
        || rest
            .as_bytes()
            .last()
            .is_some_and(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
}

fn find_throws_keyword(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while let Some(rel) = line[start..].find("throws") {
        let index = start + rel;
        let before_ok =
            index == 0 || (!bytes[index - 1].is_ascii_alphanumeric() && bytes[index - 1] != b'_');
        let end = index + "throws".len();
        let after_ok =
            end == bytes.len() || (!bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_');
        if before_ok && after_ok {
            return Some(index);
        }
        start = index + 1;
    }
    None
}

fn type_name_fragment(fragment: &str) -> bool {
    !fragment.is_empty()
        && fragment.chars().all(|ch| {
            ch.is_whitespace()
                || ch.is_ascii_alphanumeric()
                || matches!(ch, '_' | ':' | '|' | '<' | '>' | ',')
        })
}

fn effect_projection_completions<'a>(
    before: &str,
    start: usize,
    prefix: &str,
    semantic: &SemanticModel,
) -> Option<Vec<Completion<'a>>> {
    let head = before[..start].trim_end();
    let line = head.rsplit('\n').next()?;
    let (keyword, subject) = line.rsplit_once("effects")?;
    if keyword.ends_with(|character: char| character.is_ascii_alphanumeric() || character == '_') {
        return None;
    }
    let subject = subject.trim();
    let subject = if subject.is_empty() {
        None
    } else {
        let subject = subject.strip_suffix("::")?;
        if subject.is_empty()
            || !subject
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        Some(subject)
    };
    let projections = semantic
        .effect_completions
        .iter()
        .filter(|(range, _)| range.start <= start && start <= range.end)
        .min_by_key(|(range, _)| range.len());
    let mut items = Vec::new();
    for (owner, effect) in projections
        .into_iter()
        .flat_map(|(_, projections)| projections)
    {
        if subject.is_some_and(|subject| owner.as_str() != subject) {
            continue;
        }
        let path = format!("{owner}::{effect}");
        let name = if subject.is_some() {
            effect.to_string()
        } else {
            path.clone()
        };
        if name.starts_with(prefix) {
            items.push(Completion {
                name: name.into(),
                signature: format!("effect {path}").into(),
                kind: SymbolKind::Reference,
                edit: None,
            });
        }
    }
    items.sort_by(|left, right| left.name.cmp(&right.name));
    items.dedup_by(|left, right| left.name == right.name);
    Some(items)
}

fn type_slot_completions<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    prefix: &str,
    semantic: &SemanticModel,
) -> Vec<Completion<'a>> {
    let mut items = Vec::new();
    for node in std::iter::successors(node_at(root, offset), Node::parent) {
        if let Some(parameters) = node.child_by_field_name("type_parameters") {
            let mut cursor = parameters.walk();
            items.extend(
                parameters
                    .named_children(&mut cursor)
                    .filter_map(|parameter| {
                        let name = source.get(parameter.byte_range())?;
                        name.starts_with(prefix).then(|| Completion {
                            name: name.into(),
                            signature: format!("type parameter {name}").into(),
                            kind: SymbolKind::TypeParameter,
                            edit: None,
                        })
                    }),
            );
        }
    }
    let mut cursor = root.walk();
    items.extend(root.named_children(&mut cursor).filter_map(|node| {
        if node.kind() != "trait_declaration" {
            return None;
        }
        let name = source.get(node.child_by_field_name("name")?.byte_range())?;
        name.starts_with(prefix).then(|| Completion {
            name: name.into(),
            signature: format!("trait {name}").into(),
            kind: SymbolKind::Trait,
            edit: None,
        })
    }));
    let mut cursor = root.walk();
    items.extend(
        root.named_children(&mut cursor)
            .filter(|node| node.kind() == "struct_declaration")
            .filter_map(|node| struct_candidate(node, prefix, source)),
    );
    let mut cursor = root.walk();
    items.extend(
        root.named_children(&mut cursor)
            .filter(|node| node.kind() == "enum_declaration")
            .filter_map(|node| enum_candidate(node, prefix, source)),
    );
    let mut cursor = root.walk();
    items.extend(
        root.named_children(&mut cursor)
            .filter(|node| node.kind() == "type_declaration")
            .filter_map(|node| type_alias_candidate(node, prefix, source)),
    );
    items.extend(
        semantic
            .prelude_type_names()
            .filter(|name| name.starts_with(prefix))
            .map(|name| Completion {
                name: name.to_string().into(),
                signature: format!("type {name}").into(),
                kind: SymbolKind::BuiltinType,
                edit: None,
            }),
    );
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.name.clone()));
    items.sort_by(|left, right| left.name.cmp(&right.name));
    items
}

fn qualified_enum_variants<'a>(
    before: &str,
    source: &str,
    offset: usize,
    prefix_start: usize,
    prefix: &str,
    semantic: &SemanticModel,
) -> Option<Vec<Completion<'a>>> {
    let base = before[..prefix_start].trim_end().strip_suffix("::")?;
    let type_name = base
        .rsplit(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .next()
        .filter(|name| !name.is_empty())?;
    let key = enum_key_named(semantic, type_name)?;
    let end = identifier_end(source, offset);
    Some(
        semantic
            .enum_variants
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|variant| variant.name.as_str().starts_with(prefix))
            .map(|variant| {
                let (replacement, snippet) = variant_insert(
                    variant.name.as_str(),
                    false,
                    variant.has_payload,
                    &source[end..],
                );
                Completion {
                    name: variant.name.to_string().into(),
                    signature: format!("{type_name}::{}", variant.name).into(),
                    kind: SymbolKind::Enum,
                    edit: Some(CompletionEdit {
                        range: prefix_start..end,
                        replacement,
                        snippet,
                    }),
                }
            })
            .collect(),
    )
}

fn expected_shorthand_completions<'a>(
    root: Node<'_>,
    source: &str,
    offset: usize,
    prefix_start: usize,
    prefix: &str,
    semantic: &SemanticModel,
) -> Vec<Completion<'a>> {
    let Some(key) = expected_enum_in_expression(root, source, offset, prefix_start, semantic)
    else {
        return Vec::new();
    };
    let end = identifier_end(source, offset);
    semantic
        .enum_variants
        .get(&key)
        .into_iter()
        .flatten()
        .filter(|variant| {
            let label = format!(".{}", variant.name.as_str());
            variant.name.as_str().starts_with(prefix) || label.starts_with(prefix)
        })
        .map(|variant| {
            let label = format!(".{}", variant.name.as_str());
            let (replacement, snippet) = variant_insert(
                variant.name.as_str(),
                true,
                variant.has_payload,
                &source[end..],
            );
            Completion {
                name: label.into(),
                signature: variant.signature.clone().into(),
                kind: SymbolKind::Enum,
                edit: Some(CompletionEdit {
                    range: prefix_start..end,
                    replacement,
                    snippet,
                }),
            }
        })
        .collect()
}

fn expected_enum_in_expression(
    root: Node<'_>,
    source: &str,
    offset: usize,
    prefix_start: usize,
    semantic: &SemanticModel,
) -> Option<ItemKey> {
    let before = source.get(..prefix_start)?.trim_end();
    if before.ends_with(':') && !before.ends_with("::") {
        return None;
    }
    let expression_start = before.is_empty()
        || before.ends_with('=')
        || before.ends_with('(')
        || before.ends_with(',')
        || before.ends_with('{');
    if !expression_start {
        return None;
    }
    let name = expected_type_name(root, source, offset)?;
    enum_key_named(semantic, name)
}

fn enum_variant_completions<'a>(
    root: Node<'_>,
    source: &str,
    offset: usize,
    dot: usize,
    prefix_start: usize,
    prefix: &str,
    semantic: &SemanticModel,
) -> Vec<Completion<'a>> {
    let Some(key) = expected_enum_key(root, source, dot, semantic) else {
        return Vec::new();
    };
    let end = identifier_end(source, offset);
    semantic
        .enum_variants
        .get(&key)
        .into_iter()
        .flatten()
        .filter(|variant| variant.name.as_str().starts_with(prefix))
        .map(|variant| {
            let (replacement, snippet) = variant_insert(
                variant.name.as_str(),
                false,
                variant.has_payload,
                &source[end..],
            );
            Completion {
                name: variant.name.to_string().into(),
                signature: variant.signature.clone().into(),
                kind: SymbolKind::Enum,
                edit: Some(CompletionEdit {
                    range: prefix_start..end,
                    replacement,
                    snippet,
                }),
            }
        })
        .collect()
}

fn variant_insert(
    name: &str,
    leading_dot: bool,
    has_payload: bool,
    following: &str,
) -> (String, Option<String>) {
    let base = if leading_dot {
        format!(".{name}")
    } else {
        name.to_owned()
    };
    if has_payload && !following.trim_start().starts_with('(') {
        (format!("{base}()"), Some(format!("{base}($0)")))
    } else {
        (base, None)
    }
}

pub(super) fn identifier_end(source: &str, offset: usize) -> usize {
    offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count()
}

fn expected_enum_key(
    root: Node<'_>,
    source: &str,
    dot: usize,
    semantic: &SemanticModel,
) -> Option<ItemKey> {
    if let Some((_, key)) = semantic
        .enum_shorthands
        .iter()
        .rev()
        .find(|(offset, _)| *offset == dot)
    {
        return Some(*key);
    }
    if !is_shorthand_dot(source, dot) {
        return None;
    }
    let name = expected_type_name(root, source, dot)?;
    enum_key_named(semantic, name)
}

fn enum_key_named(semantic: &SemanticModel, name: &str) -> Option<ItemKey> {
    semantic
        .enum_variants
        .keys()
        .find(|key| key.name.as_str() == name)
        .copied()
}

fn is_shorthand_dot(source: &str, dot: usize) -> bool {
    if source.as_bytes().get(dot) != Some(&b'.') {
        return false;
    }
    let Some(before) = source.get(..dot) else {
        return false;
    };
    let before = before.trim_end();
    before.is_empty()
        || before.ends_with('=')
        || before.ends_with('(')
        || before.ends_with(',')
        || before.ends_with('{')
}

fn expected_type_name<'a>(root: Node<'_>, source: &'a str, offset: usize) -> Option<&'a str> {
    let mut node = node_at(root, offset)?;
    loop {
        match node.kind() {
            "let_statement" => return type_annotation_name(node, source),
            "function_declaration" | "initializer_declaration" => {
                return node
                    .child_by_field_name("return_type")
                    .and_then(|ty| type_identifier(ty, source));
            }
            "ERROR" => {
                if let Some(name) = error_type_name(node, source) {
                    return Some(name);
                }
            }
            _ => {}
        }
        node = node.parent()?;
    }
}

fn node_at(root: Node<'_>, offset: usize) -> Option<Node<'_>> {
    let end = root.end_byte();
    if end == 0 {
        return None;
    }
    if offset >= end {
        return root.descendant_for_byte_range(end.saturating_sub(1), end);
    }
    root.descendant_for_byte_range(offset, offset + 1)
        .or_else(|| {
            offset
                .checked_sub(1)
                .and_then(|start| root.descendant_for_byte_range(start, offset))
        })
}

fn type_annotation_name<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    node.child_by_field_name("type")
        .and_then(|ty| type_identifier(ty, source))
}

fn type_identifier<'a>(ty: Node<'_>, source: &'a str) -> Option<&'a str> {
    source.get(ty.child_by_field_name("name")?.byte_range())
}

fn error_type_name<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| child.kind() == "type_name")
        .and_then(|ty| type_identifier(ty, source))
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

fn enum_candidate<'a>(
    enumeration: Node<'_>,
    prefix: &str,
    source: &'a str,
) -> Option<Completion<'a>> {
    let name = source.get(enumeration.child_by_field_name("name")?.byte_range())?;
    (!name.is_empty() && name.starts_with(prefix)).then(|| Completion {
        name: name.into(),
        signature: format!("enum {name}").into(),
        kind: SymbolKind::Enum,
        edit: None,
    })
}

fn type_alias_candidate<'a>(
    declaration: Node<'_>,
    prefix: &str,
    source: &'a str,
) -> Option<Completion<'a>> {
    let name = source.get(declaration.child_by_field_name("name")?.byte_range())?;
    (!name.is_empty() && name.starts_with(prefix)).then(|| Completion {
        name: name.into(),
        signature: format!("type {name}").into(),
        kind: SymbolKind::TypeAlias,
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

#[cfg(test)]
mod tests {
    use crate::SymbolKind;

    #[test]
    fn completes_enum_variant_shorthand() {
        let cases = [
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let slot: Slot<Int> = .¦\n\
                 }",
                &["Empty", "Filled"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let slot: Slot<Int> = .Em¦\n\
                 }",
                &["Empty"],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let slot: Slot = .¦\n\
                 }",
                &["Empty", "Filled"],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     .¦\n\
                 }",
                &["Empty", "Filled"],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let slot: Slot<Int> = .¦;\n\
                     slot\n\
                 }",
                &["Empty", "Filled"],
            ),
        ];
        for (marked, expected) in cases {
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let mut names: Vec<_> = analyzed
                .completions(offset)
                .into_iter()
                .filter(|item| matches!(item.kind, SymbolKind::Enum))
                .filter(|item| !item.name.starts_with('.'))
                .filter(|item| item.name != "Slot")
                .map(|item| item.name.to_string())
                .collect();
            names.sort_unstable();
            let mut expected = expected.to_vec();
            expected.sort_unstable();
            assert_eq!(names, expected, "{marked}");
        }
    }

    #[test]
    fn completes_expected_enum_variants_in_expressions() {
        let cases = [
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let whoami: Slot = ¦\n\
                 }",
                &[".Empty", ".Filled", "Slot"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let whoami: Slot<Int> = ¦\n\
                 }",
                &[".Empty", ".Filled", "Slot"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     ¦\n\
                 }",
                &[".Empty", ".Filled", "Slot"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let whoami: Slot<Int> = .Em¦\n\
                 }",
                &["Empty"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let whoami: Slot<Int> = Slot::¦\n\
                 }",
                &["Empty", "Filled"][..],
            ),
            (
                "enum Slot<T> { Empty, Filled(T), }\n\
                 function sample() -> Slot<Int> {\n\
                     let whoami: Slot<Int> = S¦\n\
                 }",
                &["Slot"][..],
            ),
        ];
        for (marked, expected) in cases {
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let mut names: Vec<_> = analyzed
                .completions(offset)
                .into_iter()
                .filter(|item| matches!(item.kind, SymbolKind::Enum))
                .map(|item| item.name.to_string())
                .collect();
            names.sort_unstable();
            let mut expected = expected.to_vec();
            expected.sort_unstable();
            assert_eq!(names, expected, "{marked}");
        }
    }

    #[test]
    fn inserts_payload_parens_for_enum_variants() {
        let marked = "\
enum Slot<T> { Empty, Filled(T), }
function sample() -> Slot<Int> {
    let whoami: Slot<Int> = ¦
}";
        let offset = marked.find('¦').unwrap();
        let source = marked.replace('¦', "");
        let analyzed = crate::test_support::Analyzed::source(&source);
        let items = analyzed.completions(offset);
        let empty = items.iter().find(|item| item.name == ".Empty").unwrap();
        let empty_edit = empty.edit.as_ref().unwrap();
        assert_eq!(empty_edit.replacement, ".Empty");
        assert_eq!(empty_edit.snippet, None);

        let filled = items.iter().find(|item| item.name == ".Filled").unwrap();
        let filled_edit = filled.edit.as_ref().unwrap();
        assert_eq!(filled_edit.replacement, ".Filled()");
        assert_eq!(filled_edit.snippet.as_deref(), Some(".Filled($0)"));
    }

    #[test]
    fn still_completes_struct_names_in_expressions() {
        let marked = "\
struct Point { x: Int, y: Int }
function sample() -> Point {
    let point: Point = ¦
}";
        let offset = marked.find('¦').unwrap();
        let source = marked.replace('¦', "");
        let analyzed = crate::test_support::Analyzed::source(&source);
        let names: Vec<_> = analyzed
            .completions(offset)
            .into_iter()
            .map(|item| item.name.to_string())
            .collect();
        assert!(names.iter().any(|name| name == "Point"), "{names:?}");
    }

    #[test]
    fn match_and_lambda_arrows_complete_expressions() {
        for marked in [
            indoc::indoc! {r#"
                struct Point { x: Int }
                function pick(_ point: Point) -> Int {
                    match point { Point(x:) -> x¦ }
                }
            "#},
            indoc::indoc! {r#"
                struct Point { x: Int }
                function pick(_ point: Point) -> Int {
                    match point { Point(x:) -> ¦ }
                }
            "#},
            indoc::indoc! {r#"
                function pick() -> function(_ value: Int) -> Int {
                    { value -> v¦ }
                }
            "#},
        ] {
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let names: Vec<_> = analyzed
                .completions(offset)
                .into_iter()
                .map(|item| item.name)
                .collect();
            assert!(
                names.iter().any(|name| name == "x" || name == "value"),
                "{marked} -> {names:?}"
            );
        }
    }

    #[test]
    fn completing_a_variant_keeps_its_existing_arguments() {
        for marked in [
            indoc::indoc! {r#"
                function pick() -> Option<Int> { .So¦me(1) }
            "#},
            indoc::indoc! {r#"
                function pick() -> Option<Int> { Option::So¦me(1) }
            "#},
            indoc::indoc! {r#"
                function pick(_ value: Option<Int>) -> Int {
                    match value { .So¦me(number) -> number, .None -> 0 }
                }
            "#},
        ] {
            let offset = marked.find('¦').unwrap();
            let mut source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let edit = analyzed
                .completions(offset)
                .into_iter()
                .find(|item| item.name == "Some")
                .unwrap()
                .edit
                .unwrap();
            assert!(edit.snippet.is_none());
            drop(analyzed);
            let original = source.clone();
            source.replace_range(edit.range, &edit.replacement);
            assert_eq!(source, original);
        }
    }

    #[test]
    fn completes_trait_methods_and_scoped_type_and_effect_names() {
        let declarations = indoc::indoc! {r#"
            trait Source<T> {
                effect Read;
                function read(self) -> T effects Read;
            }
        "#};
        for (example, expected) in [
            (
                "function get<S>(_ source: S) -> Int effects S::Read when S: Source<Int> { source.r¦ }",
                "read",
            ),
            (
                "function get(_ source: Source<Int>) -> Int { source.r¦ }",
                "read",
            ),
            ("function get<T>(_ value: T) -> T¦ { value }", "T"),
            ("function get<T>() -> So¦ { return; }", "Source"),
            (
                "function get<S>(_ source: S) -> Int effects S::R¦ when S: Source<Int> { source.read() }",
                "Read",
            ),
        ] {
            let marked = format!("{declarations}\n{example}");
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
            let item = items
                .iter()
                .find(|item| item.name == expected)
                .unwrap_or_else(|| {
                    panic!(
                        "{example}: {:?}",
                        items.iter().map(|item| &item.name).collect::<Vec<_>>()
                    )
                });
            if expected == "read" {
                assert!(item.signature.contains("-> Int"), "{}", item.signature);
            }
        }
    }

    #[test]
    fn hovers_associated_effect_declarations_and_projections() {
        let source = indoc::indoc! {r#"
            trait Source {
                effect Read;
                function read(self) -> Int effects Read;
            }

            function get<S>(_ source: S) -> Int effects S::Read when S: Source {
                source.read()
            }
        "#};
        let analyzed = crate::test_support::Analyzed::source(source);
        for occurrence in ["effect Read", "effects Read", "effects S::Read"] {
            let offset = source.find(occurrence).unwrap() + occurrence.len() - 1;
            let symbol = analyzed.symbol_at(offset).unwrap();
            assert_eq!(symbol.signature, "effect Source::Read");
        }
    }

    #[test]
    fn completes_and_hovers_enclosing_loop_labels() {
        let source = indoc::indoc! {r#"
            function run() -> Unit {
                outer: while true {
                    while true {
                        continue outer;
                    }
                }
            }
        "#};
        let offset = source.rfind("outer").unwrap();
        let analyzed = crate::test_support::Analyzed::source(source);
        assert_eq!(
            analyzed.symbol_at(offset).unwrap().signature,
            "loop label outer"
        );

        for name in ["", "o"] {
            let partial = source.replace("continue outer", &format!("continue {name}"));
            let analyzed = crate::test_support::Analyzed::source(&partial);
            let items = analyzed.completions(offset + name.len());
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].name, "outer");
        }
    }

    #[test]
    fn completes_and_hovers_typed_entry_fields() {
        for marked in [
            indoc::indoc! {r#"
                function quota(_ entry: Entry<String, Int>) -> Int {
                    entry.¦value
                }
            "#},
            indoc::indoc! {r#"
                function quota(_ counts: IndexMap<String, Int>) -> Int {
                    for entry in counts {
                        return entry.¦value;
                    }
                    0
                }
            "#},
        ] {
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
            let signatures: Vec<_> = items.iter().map(|item| item.signature.as_ref()).collect();
            // `Entry` is `Debug`, `Equatable`, and `Hashable`, so those methods follow the fields.
            assert_eq!(
                signatures,
                [
                    "let key: String",
                    "let value: Int",
                    "function debug<K, V>(_ self: Entry<K, V>, into var out: DebugWriter) -> Unit",
                    "function equals<K, V>(_ self: Entry<K, V>, _ rhs: Entry<K, V>) -> Bool",
                    "function hash<K, V>(_ self: Entry<K, V>, into var hasher: Hasher) -> Unit",
                ]
            );
            let (_, hover) = analyzed
                .analysis()
                .symbol_at(crate::FileId::new(0), offset)
                .unwrap();
            assert_eq!(hover.signature, "let value: Int");
        }
    }

    #[test]
    fn type_slots_offer_only_types() {
        let cases = [
            "struct Failed {}\n\
             function fail() -> ¦ {\n\
             }\n",
            "struct Failed {}\n\
             function fail() -> Int throws ¦ {\n\
                 throw(Failed())\n\
             }\n",
            "struct Failed {}\n\
             struct Other {}\n\
             function fail() -> Int throws Failed | ¦ {\n\
                 throw(Failed())\n\
             }\n",
        ];
        for marked in cases {
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let items = analyzed.completions(offset);
            let names: Vec<_> = items.iter().map(|item| item.name.to_string()).collect();
            assert!(
                names.iter().any(|name| name == "Failed"),
                "{marked} -> {names:?}"
            );
            assert!(
                names.iter().any(|name| name == "Never" || name == "Int"),
                "{marked} -> {names:?}"
            );
            assert!(
                items.iter().all(|item| matches!(
                    item.kind,
                    SymbolKind::Struct
                        | SymbolKind::Enum
                        | SymbolKind::TypeAlias
                        | SymbolKind::BuiltinType
                )),
                "{marked} -> {names:?}"
            );
            assert!(
                items
                    .iter()
                    .all(|item| !matches!(item.kind, SymbolKind::Function | SymbolKind::Operation)),
                "{marked} -> {names:?}"
            );
        }

        let marked = "\
struct Failed {}
function fail() -> F¦ {
}
";
        let offset = marked.find('¦').unwrap();
        let source = marked.replace('¦', "");
        let mut names: Vec<_> = crate::test_support::Analyzed::source(&source)
            .completions(offset)
            .into_iter()
            .map(|item| item.name.to_string())
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Failed",
                "Field",
                "Float",
                "Float32",
                "Float64",
                "FromElements",
                "FromEntries",
                "FromInterpolation"
            ]
        );
    }
}
