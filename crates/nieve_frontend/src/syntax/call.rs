use tree_sitter::Node;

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
        .filter(|child| child.kind() != "comment");
    if header.next()?.kind() != "function" || header.next()?.kind() != "identifier" {
        return None;
    }
    let parameters = header.next()?;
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
) -> Option<Node<'tree>> {
    callee_declaration(functions, scope, source, callee)?.child_by_field_name("parameters")
}

pub(super) fn callee_declaration<'tree>(
    functions: &[Node<'tree>],
    scope: Option<Node<'_>>,
    source: &str,
    callee: Node<'_>,
) -> Option<Node<'tree>> {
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
    let mut matching = functions
        .iter()
        .filter(|node| field_text(**node, "name", source) == Some(callee));
    let declaration = *matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some(declaration)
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

pub(super) fn argument_slot<'tree>(
    mut tokens: impl Iterator<Item = Node<'tree>>,
) -> Option<(Node<'tree>, usize)> {
    // An unfinished call may be inside an ERROR node. Its concrete tokens
    // still identify the callee and delimiters without a second parse.
    let mut depth = 0;
    let mut index = 0;
    while let Some(token) = tokens.next() {
        match token.kind() {
            "{" | "}" => return None,
            ")" => depth += 1,
            "(" if depth == 0 => {
                let callee = tokens.next()?;
                if callee.kind() != "identifier"
                    || tokens.next().is_some_and(|node| node.kind() == "function")
                {
                    return None;
                }
                return Some((callee, index));
            }
            "(" => depth -= 1,
            "," if depth == 0 => index += 1,
            _ => {}
        }
    }
    None
}

pub(super) fn tokens_before(root: Node<'_>, before: usize) -> impl Iterator<Item = Node<'_>> {
    let mut pending = vec![root];
    std::iter::from_fn(move || {
        while let Some(node) = pending.pop() {
            if node.start_byte() >= before || node.is_missing() || node.kind() == "comment" {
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
