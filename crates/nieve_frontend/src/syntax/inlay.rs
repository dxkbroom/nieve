use tree_sitter::Node;

use super::call;
use crate::semantic::SemanticModel;

pub struct ParameterTypeHint<'a> {
    pub offset: usize,
    pub expected_type: &'a str,
}

pub(super) fn collect<'a>(
    root: Node<'_>,
    source: &'a str,
    semantic: &SemanticModel<'a>,
) -> Vec<ParameterTypeHint<'a>> {
    let functions = call::functions(root);
    let mut pending = vec![root];
    let mut hints = Vec::new();
    while let Some(node) = pending.pop() {
        if node.kind() == "call_expression" {
            call_hints(node, &functions, source, semantic, &mut hints);
        }
        let mut cursor = node.walk();
        pending.extend(node.named_children(&mut cursor));
    }
    hints.sort_by_key(|hint| hint.offset);
    hints
}

fn call_hints<'a>(
    node: Node<'_>,
    functions: &[Node<'_>],
    source: &'a str,
    semantic: &SemanticModel<'a>,
    hints: &mut Vec<ParameterTypeHint<'a>>,
) {
    let (Some(callee), Some(arguments)) = (
        node.child_by_field_name("callee"),
        node.child_by_field_name("arguments"),
    ) else {
        return;
    };
    if call::is_local(semantic, source, callee) {
        return;
    }
    let Some(parameters) = call::callee_parameters(
        functions,
        call::local_scope(node),
        source,
        callee,
        Some(arguments),
    ) else {
        return;
    };
    let mut arg_cursor = arguments.walk();
    let mut param_cursor = parameters.walk();
    let args = arguments
        .named_children(&mut arg_cursor)
        .filter(|node| node.kind() == "argument");
    let params = parameters
        .named_children(&mut param_cursor)
        .filter(|node| node.kind() == "parameter");
    for (arg, param) in args.zip(params) {
        if !call::matches_label(param, arg, source) {
            continue;
        }
        if let (Some(value), Some(ty)) = (
            arg.child_by_field_name("value"),
            param.child_by_field_name("type"),
        ) && !value.is_missing()
            && !value.has_error()
            && !ty.has_error()
            && let Some(expected_type) = source.get(ty.byte_range())
            && !expected_type.is_empty()
        {
            hints.push(ParameterTypeHint {
                offset: value.start_byte(),
                expected_type,
            });
        }
    }
}
