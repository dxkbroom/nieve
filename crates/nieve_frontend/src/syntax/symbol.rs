use std::{borrow::Cow, collections::HashSet, ops::Range};

use tree_sitter::Node;

use super::{argument_label, call};
use crate::semantic::{SemanticModel, Symbol, SymbolKind};

pub struct Completion<'a> {
    pub name: Cow<'a, str>,
    pub signature: Cow<'a, str>,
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
    semantic: &SemanticModel<'a>,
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

    let functions = call::functions(root);
    let scope = functions
        .iter()
        .find(|function| {
            function
                .child_by_field_name("body")
                .is_some_and(|body| body.start_byte() < offset && offset < body.end_byte())
        })
        .and_then(|function| function.child_by_field_name("parameters"));
    let mut items = argument_label::complete(root, source, offset, prefix, callables, semantic);
    items.extend(
        semantic
            .local_symbols_at(offset)
            .filter_map(|symbol| candidate(symbol, prefix, source)),
    );
    if let Some(scope) = scope {
        let mut cursor = scope.walk();
        items.extend(
            scope
                .named_children(&mut cursor)
                .filter_map(|node| parameter_symbol(node, source))
                .filter_map(|symbol| candidate(symbol, prefix, source)),
        );
    }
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

fn candidate<'a>(symbol: Symbol<'a>, prefix: &str, source: &'a str) -> Option<Completion<'a>> {
    let name = source.get(symbol.definition)?;
    (!name.is_empty() && name.starts_with(prefix)).then_some(Completion {
        name: name.into(),
        signature: symbol.signature,
        kind: symbol.kind,
        edit: None,
    })
}

fn function_symbol<'a>(function: Node<'_>, source: &'a str) -> Option<Symbol<'a>> {
    let name = function.child_by_field_name("name")?;
    Some(Symbol {
        signature: call::signature(function, source)?.into(),
        definition: name.byte_range(),
        kind: SymbolKind::Function,
    })
}

fn parameter_symbol<'a>(parameter: Node<'_>, source: &'a str) -> Option<Symbol<'a>> {
    Some(Symbol {
        signature: source.get(parameter.byte_range())?.into(),
        definition: parameter.child_by_field_name("binding")?.byte_range(),
        kind: SymbolKind::Parameter,
    })
}
