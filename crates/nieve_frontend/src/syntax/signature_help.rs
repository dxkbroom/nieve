use tree_sitter::Node;

use super::call;

pub struct CallSignature<'a> {
    pub label: &'a str,
    pub parameters: Vec<&'a str>,
    pub active_parameter: Option<usize>,
}

pub(super) fn at<'a>(root: Node<'_>, source: &'a str, offset: usize) -> Option<CallSignature<'a>> {
    if !source.is_char_boundary(offset) {
        return None;
    }
    if let Some(before) = offset.checked_sub(1)
        && root
            .descendant_for_byte_range(before, offset)
            .is_some_and(|node| node.kind() == "comment")
    {
        return None;
    }

    let (callee, index) = call::argument_slot(call::tokens_before(root, offset))?;
    let declaration = call::callee_declaration(
        &call::functions(root),
        call::local_scope(callee),
        source,
        callee,
    )?;
    let label = call::signature(declaration, source)?;
    let parameters = declaration.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let parameters: Vec<_> = parameters
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "parameter")
        .map(|node| source.get(node.byte_range()))
        .collect::<Option<_>>()?;
    let active_parameter = parameters.len().checked_sub(1).map(|last| index.min(last));
    Some(CallSignature {
        label,
        parameters,
        active_parameter,
    })
}
