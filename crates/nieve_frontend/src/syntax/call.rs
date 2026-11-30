use tree_sitter::Node;

pub(super) fn functions(root: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|node| node.kind() == "function_declaration")
        .collect()
}

pub(super) fn local_scope(mut node: Node<'_>) -> Option<Node<'_>> {
    while node.kind() != "function_declaration" {
        node = node.parent()?;
    }
    node.child_by_field_name("parameters")
}

pub(super) fn callee_parameters<'tree>(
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
    let declaration = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    declaration.child_by_field_name("parameters")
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
