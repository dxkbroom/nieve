use std::{collections::HashSet, ops::Range};

use tree_sitter::Node;

use super::{argument_label, call};

pub struct Symbol<'a> {
    pub signature: &'a str,
    pub definition: Range<usize>,
}

#[derive(Clone, Copy)]
pub enum SymbolKind {
    ArgumentLabel,
    Function,
    Parameter,
}

pub struct Completion<'a> {
    pub name: &'a str,
    pub signature: &'a str,
    pub kind: SymbolKind,
    pub edit: Option<CompletionEdit>,
}

pub struct CompletionEdit {
    pub range: Range<usize>,
    pub replacement: String,
}

pub(super) fn completions<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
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

    let functions = call::functions(root);
    let scope = functions
        .iter()
        .find(|function| {
            function
                .child_by_field_name("body")
                .is_some_and(|body| body.start_byte() < offset && offset < body.end_byte())
        })
        .and_then(|function| function.child_by_field_name("parameters"));
    let mut items: Vec<_> =
        argument_label::complete(root, source, offset, prefix, &functions, scope)
            .into_iter()
            .collect();
    if let Some(scope) = scope {
        let mut cursor = scope.walk();
        items.extend(
            scope
                .named_children(&mut cursor)
                .filter_map(|node| parameter_symbol(node, source))
                .filter_map(|symbol| candidate(symbol, SymbolKind::Parameter, prefix, source)),
        );
    }
    items.extend(
        functions
            .into_iter()
            .filter_map(|node| function_symbol(node, source))
            .filter_map(|symbol| candidate(symbol, SymbolKind::Function, prefix, source)),
    );
    let mut seen = HashSet::new();
    items.retain(|item| matches!(item.kind, SymbolKind::ArgumentLabel) || seen.insert(item.name));
    items
}

fn candidate<'a>(
    symbol: Symbol<'a>,
    kind: SymbolKind,
    prefix: &str,
    source: &'a str,
) -> Option<Completion<'a>> {
    let name = source.get(symbol.definition)?;
    (!name.is_empty() && name.starts_with(prefix)).then_some(Completion {
        name,
        signature: symbol.signature,
        kind,
        edit: None,
    })
}

pub(super) fn at<'a>(root: Node<'_>, source: &'a str, offset: usize) -> Option<Symbol<'a>> {
    if offset >= source.len() {
        return None;
    }
    let name = root.descendant_for_byte_range(offset, offset + 1)?;
    resolve(root, source, name)
}

pub(super) fn references(
    root: Node<'_>,
    source: &str,
    offset: usize,
    include_declaration: bool,
) -> Vec<Range<usize>> {
    let Some(target) = at(root, source, offset) else {
        return Vec::new();
    };
    let spelling = &source[target.definition.clone()];
    let mut spans = Vec::new();
    if include_declaration {
        spans.push(target.definition.clone());
    }

    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if node.kind() == "identifier" {
            let span = node.byte_range();
            if span != target.definition
                && source.get(span.clone()) == Some(spelling)
                && resolve(root, source, node)
                    .is_some_and(|symbol| symbol.definition == target.definition)
            {
                spans.push(span);
            }
        } else {
            let mut cursor = node.walk();
            pending.extend(node.named_children(&mut cursor));
        }
    }
    spans.sort_by_key(|span| span.start);
    spans
}

fn resolve<'a>(root: Node<'_>, source: &'a str, name: Node<'_>) -> Option<Symbol<'a>> {
    if name.kind() != "identifier" || name.is_missing() {
        return None;
    }
    let parent = name.parent()?;
    let spelling = source.get(name.byte_range())?;
    match parent.kind() {
        "function_declaration" if parent.child_by_field_name("name") == Some(name) => {
            return function_symbol(parent, source);
        }
        "parameter" if parent.child_by_field_name("binding") == Some(name) => {
            return parameter_symbol(parent, source);
        }
        "parameter" if call::external_label(parent, source) == Some(name) => {
            return Some(Symbol {
                signature: source.get(parent.byte_range())?,
                definition: name.byte_range(),
            });
        }
        "block" => {}
        "argument" if parent.child_by_field_name("label") == Some(name) => {
            return label_symbol(root, parent, source);
        }
        "argument" if parent.child_by_field_name("value") == Some(name) => {}
        "call_expression" if parent.child_by_field_name("callee") == Some(name) => {}
        _ => return None,
    }

    if let Some(parameters) = call::local_scope(parent) {
        let mut cursor = parameters.walk();
        for parameter in parameters.named_children(&mut cursor) {
            if let Some(binding) = parameter.child_by_field_name("binding")
                && source.get(binding.byte_range()) == Some(spelling)
            {
                return parameter_symbol(parameter, source);
            }
        }
    }

    let mut cursor = root.walk();
    let mut matching = root.named_children(&mut cursor).filter(|node| {
        node.kind() == "function_declaration"
            && node
                .child_by_field_name("name")
                .and_then(|name| source.get(name.byte_range()))
                == Some(spelling)
    });
    let declaration = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    function_symbol(declaration, source)
}

fn label_symbol<'a>(root: Node<'_>, argument: Node<'_>, source: &'a str) -> Option<Symbol<'a>> {
    let arguments = argument.parent()?;
    let expression = arguments.parent()?;
    let callee = expression.child_by_field_name("callee")?;
    let functions = call::functions(root);
    let parameters =
        call::callee_parameters(&functions, call::local_scope(expression), source, callee)?;
    let mut cursor = arguments.walk();
    let index = arguments
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument")
        .position(|node| node == argument)?;
    let parameter = call::parameter_at(parameters, index)?;
    if !call::matches_label(parameter, argument, source) {
        return None;
    }
    Some(Symbol {
        signature: source.get(parameter.byte_range())?,
        definition: call::external_label(parameter, source)?.byte_range(),
    })
}

fn function_symbol<'a>(function: Node<'_>, source: &'a str) -> Option<Symbol<'a>> {
    let name = function.child_by_field_name("name")?;
    Some(Symbol {
        signature: call::signature(function, source)?,
        definition: name.byte_range(),
    })
}

fn parameter_symbol<'a>(parameter: Node<'_>, source: &'a str) -> Option<Symbol<'a>> {
    Some(Symbol {
        signature: source.get(parameter.byte_range())?,
        definition: parameter.child_by_field_name("binding")?.byte_range(),
    })
}
