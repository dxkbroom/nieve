use tree_sitter::Node;

use crate::semantic::SemanticModel;

pub(super) fn is_local(semantic: &SemanticModel, source: &str, callee: Node<'_>) -> bool {
    source
        .get(callee.byte_range())
        .is_some_and(|name| semantic.has_local(name, callee.start_byte()))
}

#[derive(Clone, Copy)]
pub(super) struct Callable<'tree, 'a> {
    pub node: Node<'tree>,
    pub source: &'a str,
}

pub(super) fn functions(root: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|node| node.kind() == "function_declaration")
        .collect()
}

pub(super) fn local_scope(mut node: Node<'_>) -> Option<Node<'_>> {
    let offset = node.start_byte();
    while node.kind() != "function_declaration" {
        if node.is_error()
            && let Some(parameters) = recovered_parameters(node, offset)
        {
            return Some(parameters);
        }
        node = node.parent()?;
    }
    node.child_by_field_name("parameters")
}

fn recovered_parameters(node: Node<'_>, offset: usize) -> Option<Node<'_>> {
    // Without a closing brace, the parser can retain the header as children of
    // a single ERROR node that also contains the unfinished body.
    let mut cursor = node.walk();
    let mut header = node
        .children(&mut cursor)
        .filter(|child| !matches!(child.kind(), "comment" | "doc_comment"));
    let first = header.next()?;
    let keyword = if first.kind() == "pub" {
        header.next()?
    } else {
        first
    };
    let name = header.next()?;
    if keyword.kind() != "function" || name.kind() != "identifier" {
        return None;
    }
    let mut parameters = header.next()?;
    if parameters.kind() == "type_parameters" {
        parameters = header.next()?;
    }
    if parameters.kind() != "parameter_list"
        || header.next()?.kind() != "->"
        || header.next()?.kind() != "type_name"
    {
        return None;
    }
    let brace = header.next()?;
    (brace.kind() == "{" && brace.end_byte() <= offset).then_some(parameters)
}

pub(super) fn callee_parameters<'tree>(
    functions: &[Node<'tree>],
    scope: Option<Node<'_>>,
    source: &str,
    callee: Node<'_>,
    arguments: Option<Node<'_>>,
) -> Option<Node<'tree>> {
    select_callee(functions, scope, source, callee, arguments)?.child_by_field_name("parameters")
}

/// Overloads that can still accept an argument at `argument_index`.
pub(super) fn applicable_callees<'tree, 'a>(
    functions: &[Callable<'tree, 'a>],
    source: &str,
    callee: Node<'_>,
    argument_index: usize,
    labels: &[Option<&str>],
) -> Vec<Callable<'tree, 'a>> {
    let Some(name) = callee_name(local_scope(callee), source, callee) else {
        return Vec::new();
    };
    let candidates: Vec<_> = functions
        .iter()
        .copied()
        .filter(|function| field_text(function.node, "name", function.source) == Some(name))
        .collect();
    let with_slot: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|declaration| parameter_count(declaration.node) > argument_index)
        .filter(|declaration| matches_partial_labels(declaration.node, labels, declaration.source))
        .collect();
    if !with_slot.is_empty() {
        return with_slot;
    }
    // `name(¦)` for a nullary function: show help only when the family is unique.
    if argument_index == 0 {
        let empty: Vec<_> = candidates
            .into_iter()
            .filter(|declaration| parameter_count(declaration.node) == 0)
            .collect();
        if empty.len() == 1 {
            return empty;
        }
    }
    Vec::new()
}

fn matches_partial_labels(declaration: Node<'_>, labels: &[Option<&str>], source: &str) -> bool {
    let Some(parameters) = declaration.child_by_field_name("parameters") else {
        return labels.iter().all(|label| label.is_none());
    };
    labels.iter().enumerate().all(|(index, label)| {
        let Some(expected) = label else {
            return true;
        };
        parameter_at(parameters, index)
            .and_then(|parameter| external_label(parameter, source))
            .and_then(|label| source.get(label.byte_range()))
            == Some(*expected)
    })
}

/// Unique overload matching the full argument list, if any.
pub(super) fn select_callee<'tree>(
    functions: &[Node<'tree>],
    scope: Option<Node<'_>>,
    source: &str,
    callee: Node<'_>,
    arguments: Option<Node<'_>>,
) -> Option<Node<'tree>> {
    let mut candidates = callee_candidates(functions, scope, source, callee);
    if let Some(arguments) = arguments {
        let arity = argument_count(arguments);
        candidates.retain(|declaration| parameter_count(*declaration) == arity);
        candidates.retain(|declaration| {
            declaration
                .child_by_field_name("parameters")
                .is_some_and(|parameters| arguments_match(parameters, arguments, source))
        });
    }
    match candidates.as_slice() {
        [declaration] => Some(*declaration),
        _ => None,
    }
}

fn callee_candidates<'tree>(
    functions: &[Node<'tree>],
    scope: Option<Node<'_>>,
    source: &str,
    callee: Node<'_>,
) -> Vec<Node<'tree>> {
    let Some(callee) = callee_name(scope, source, callee) else {
        return Vec::new();
    };
    functions
        .iter()
        .copied()
        .filter(|node| field_text(*node, "name", source) == Some(callee))
        .collect()
}

fn callee_name<'a>(scope: Option<Node<'_>>, source: &'a str, callee: Node<'_>) -> Option<&'a str> {
    let callee = source.get(callee.byte_range())?;
    if let Some(scope) = scope {
        let mut cursor = scope.walk();
        if scope
            .named_children(&mut cursor)
            .any(|parameter| field_text(parameter, "binding", source) == Some(callee))
        {
            return None;
        }
    }
    Some(callee)
}

fn parameter_count(function: Node<'_>) -> usize {
    let Some(parameters) = function.child_by_field_name("parameters") else {
        return 0;
    };
    let mut cursor = parameters.walk();
    parameters
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "parameter")
        .count()
}

fn argument_count(arguments: Node<'_>) -> usize {
    let mut cursor = arguments.walk();
    arguments
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument")
        .count()
}

fn arguments_match(parameters: Node<'_>, arguments: Node<'_>, source: &str) -> bool {
    let mut param_cursor = parameters.walk();
    let mut arg_cursor = arguments.walk();
    let params: Vec<_> = parameters
        .named_children(&mut param_cursor)
        .filter(|node| node.kind() == "parameter")
        .collect();
    let args: Vec<_> = arguments
        .named_children(&mut arg_cursor)
        .filter(|node| node.kind() == "argument")
        .collect();
    params.len() == args.len()
        && params
            .iter()
            .zip(&args)
            .all(|(parameter, argument)| matches_label(*parameter, *argument, source))
}

pub(super) fn signature<'a>(function: Node<'_>, source: &'a str) -> Option<&'a str> {
    let body = function.child_by_field_name("body")?;
    Some(
        source
            .get(function.start_byte()..body.start_byte())?
            .trim_end(),
    )
}

pub(super) fn parameter_at(parameters: Node<'_>, index: usize) -> Option<Node<'_>> {
    let mut cursor = parameters.walk();
    parameters
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "parameter")
        .nth(index)
}

pub(super) fn external_label<'tree>(parameter: Node<'tree>, source: &str) -> Option<Node<'tree>> {
    let label = parameter
        .child_by_field_name("external_label")
        .or_else(|| parameter.child_by_field_name("binding"))?;
    (!label.is_missing() && source.get(label.byte_range())? != "_").then_some(label)
}

pub(super) fn matches_label(parameter: Node<'_>, argument: Node<'_>, source: &str) -> bool {
    let expected =
        external_label(parameter, source).and_then(|label| source.get(label.byte_range()));
    expected == field_text(argument, "label", source)
}

fn field_text<'a>(node: Node<'_>, field: &str, source: &'a str) -> Option<&'a str> {
    let child = node.child_by_field_name(field)?;
    if child.is_missing() {
        return None;
    }
    source.get(child.byte_range())
}

/// Cursor inside a trailing lambda: the trailing block is the last argument.
pub(super) fn trailing_argument_context(
    root: Node<'_>,
    offset: usize,
) -> Option<(Node<'_>, usize, Vec<Option<&str>>)> {
    let end = root.end_byte();
    if end == 0 {
        return None;
    }
    let start = offset.min(end.saturating_sub(1));
    let finish = start.saturating_add(1).min(end);
    let mut node = root.descendant_for_byte_range(start, finish)?;
    loop {
        if node.kind() == "call_expression"
            && let Some(trailing) = node.child_by_field_name("trailing_lambda")
            && trailing.start_byte() <= offset
            && offset <= trailing.end_byte()
        {
            let mut extra = 0;
            let mut callee = node.child_by_field_name("callee")?;
            while callee.kind() == "call_expression" {
                extra += callee
                    .child_by_field_name("arguments")
                    .map(argument_count)
                    .unwrap_or(0);
                callee = callee.child_by_field_name("callee")?;
            }
            if callee.kind() == "field_expression" {
                callee = callee.child_by_field_name("name")?;
            }
            let paren_args = node
                .child_by_field_name("arguments")
                .map(argument_count)
                .unwrap_or(0);
            let index = extra + paren_args;
            return Some((callee, index, vec![None; index + 1]));
        }
        node = node.parent()?;
        if node == root {
            return None;
        }
    }
}

/// Callee, active argument index, and labels seen so far (including the current slot).
pub(super) fn argument_context<'tree, 'a>(
    tokens: impl Iterator<Item = Node<'tree>>,
    source: &'a str,
    offset: usize,
) -> Option<(Node<'tree>, usize, Vec<Option<&'a str>>)> {
    argument_context_for(tokens, source, offset, |callee| {
        matches!(callee.kind(), "identifier" | "Self" | "qualified_name")
    })
}

pub(super) fn argument_context_for<'tree, 'a>(
    mut tokens: impl Iterator<Item = Node<'tree>>,
    source: &'a str,
    offset: usize,
    accepts_callee: impl Fn(Node<'tree>) -> bool,
) -> Option<(Node<'tree>, usize, Vec<Option<&'a str>>)> {
    // An unfinished call may be inside an ERROR node. Its concrete tokens
    // still identify the callee, delimiters and labels without a second parse.
    // `tokens` are yielded from the cursor backwards.
    let mut depth = 0;
    let mut blocks = 0;
    let mut brackets = 0;
    let mut labels_rev = Vec::new();
    let mut current_label = None;
    let mut expect_label = false;
    while let Some(token) = tokens.next() {
        match token.kind() {
            "}" => blocks += 1,
            "{" if blocks == 0 => return None,
            "{" => blocks -= 1,
            _ if blocks > 0 => {}
            "]" => brackets += 1,
            "[" if brackets > 0 => brackets -= 1,
            "[" if depth == 0 => {
                labels_rev.clear();
                current_label = None;
                expect_label = false;
            }
            _ if brackets > 0 => {}
            ">" => skip_type_arguments(&mut tokens)?,
            ")" => depth += 1,
            // An interpolation hole, `"\(value, width: 4)"`: the `\(` stands for the callee.
            "\\(" if depth == 0 => {
                if current_label.is_none() && labels_rev.is_empty() {
                    current_label = label_before(source, offset);
                }
                labels_rev.push(current_label);
                labels_rev.reverse();
                let index = labels_rev.len().saturating_sub(1);
                return Some((token, index, labels_rev));
            }
            "(" if depth == 0 => {
                if current_label.is_none() && labels_rev.is_empty() {
                    current_label = label_before(source, offset);
                }
                labels_rev.push(current_label);
                let mut callee = tokens.next()?;
                if callee.kind() == ">" {
                    skip_type_arguments(&mut tokens)?;
                    callee = tokens.next()?;
                }
                let mut previous = tokens.next();
                if previous.is_some_and(|node| node.kind() == ">") {
                    skip_type_arguments(&mut tokens)?;
                    previous = tokens.next();
                }
                // `Event::Moved(...)` — promote the variant leaf to its qualified_name.
                if previous.is_some_and(|node| node.kind() == "::")
                    && let Some(parent) = callee
                        .parent()
                        .filter(|node| matches!(node.kind(), "qualified_name" | "module_path"))
                {
                    callee = parent;
                    previous = tokens.next();
                }
                if let Some(path) = callee.parent().filter(|node| node.kind() == "module_path") {
                    callee = path;
                }
                if !accepts_callee(callee) {
                    return None;
                }
                if previous.is_some_and(|node| {
                    matches!(node.kind(), "function" | "literal" | "loader" | "searcher")
                }) {
                    return None;
                }
                labels_rev.reverse();
                let index = labels_rev.len().saturating_sub(1);
                return Some((callee, index, labels_rev));
            }
            "(" => depth -= 1,
            "," if depth == 0 => {
                labels_rev.push(current_label);
                current_label = None;
                expect_label = false;
            }
            ":" if depth == 0 => expect_label = true,
            "identifier" | "when" | "as"
                if depth == 0 && expect_label && current_label.is_none() =>
            {
                current_label = source.get(token.byte_range());
                expect_label = false;
            }
            _ => {}
        }
    }
    None
}

fn skip_type_arguments<'tree>(tokens: &mut impl Iterator<Item = Node<'tree>>) -> Option<()> {
    let mut depth = 1;
    for token in tokens {
        match token.kind() {
            "<" => {
                depth -= 1;
                if depth == 0 {
                    return Some(());
                }
            }
            ">" => depth += 1,
            "identifier" | "," => {}
            _ => return None,
        }
    }
    None
}

/// Label for the active argument when the cursor is on or just after `:`.
fn label_before(source: &str, mut offset: usize) -> Option<&str> {
    let bytes = source.as_bytes();
    offset = offset.min(bytes.len());
    while offset > 0 && bytes[offset - 1].is_ascii_whitespace() {
        offset -= 1;
    }
    if offset < bytes.len() && bytes[offset] == b':' {
        // Cursor is on the colon; the label is the identifier before it.
    } else if offset > 0 && bytes[offset - 1] == b':' {
        offset -= 1;
    } else {
        return None;
    }
    let mut start = offset;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    let name = source.get(start..offset)?;
    (!name.is_empty() && !name.as_bytes()[0].is_ascii_digit()).then_some(name)
}

pub(super) fn tokens_before(root: Node<'_>, before: usize) -> impl Iterator<Item = Node<'_>> {
    let mut pending = vec![root];
    std::iter::from_fn(move || {
        while let Some(node) = pending.pop() {
            if node.start_byte() >= before
                || node.is_missing()
                || matches!(node.kind(), "comment" | "doc_comment_line")
            {
                continue;
            }
            if node.child_count() == 0 {
                if node.end_byte() <= before {
                    return Some(node);
                }
            } else {
                let mut cursor = node.walk();
                pending.extend(node.children(&mut cursor));
            }
        }
        None
    })
}
