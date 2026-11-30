use tree_sitter::Node;

use super::{Argument, Block, Expr, Function, Parameter, ParameterLabel, SourceFile, Text};

pub(in crate::syntax) fn lower<'a>(root: Node<'_>, source: &'a str) -> SourceFile<'a> {
    SourceFile {
        functions: children(root, "function_declaration", |node| function(node, source)),
    }
}

fn function<'a>(node: Node<'_>, source: &'a str) -> Function<'a> {
    Function {
        span: node.byte_range(),
        name: field(node, "name", source),
        parameters: node
            .child_by_field_name("parameters")
            .map(|list| children(list, "parameter", |node| parameter(node, source)))
            .unwrap_or_default(),
        return_type: type_field(node, "return_type", source),
        body: node.child_by_field_name("body").map(|body| Block {
            span: body.byte_range(),
            tail: body
                .child_by_field_name("tail")
                .and_then(|tail| expression(tail, source)),
        }),
    }
}

fn parameter<'a>(node: Node<'_>, source: &'a str) -> Parameter<'a> {
    let external_label = match field(node, "external_label", source) {
        Some(label) if label.text == "_" => ParameterLabel::Positional(label),
        Some(label) => ParameterLabel::Named(label),
        None => ParameterLabel::Implicit,
    };
    Parameter {
        span: node.byte_range(),
        external_label,
        binding: field(node, "binding", source),
        ty: type_field(node, "type", source),
    }
}

fn expression<'a>(node: Node<'_>, source: &'a str) -> Option<Expr<'a>> {
    match node.kind() {
        "identifier" => text(node, source).map(Expr::Name),
        "integer" => text(node, source).map(Expr::Integer),
        "call_expression" => Some(Expr::Call {
            span: node.byte_range(),
            callee: field(node, "callee", source),
            arguments: node
                .child_by_field_name("arguments")
                .map(|list| {
                    children(list, "argument", |node| Argument {
                        span: node.byte_range(),
                        label: field(node, "label", source),
                        value: node
                            .child_by_field_name("value")
                            .and_then(|value| expression(value, source)),
                    })
                })
                .unwrap_or_default(),
        }),
        _ => None,
    }
}

fn children<T>(node: Node<'_>, kind: &str, lower: impl FnMut(Node<'_>) -> T) -> Vec<T> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == kind)
        .map(lower)
        .collect()
}

fn type_field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<Text<'a>> {
    let ty = node.child_by_field_name(name)?;
    text(ty.named_child(0)?, source)
}

fn field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<Text<'a>> {
    text(node.child_by_field_name(name)?, source)
}

fn text<'a>(node: Node<'_>, source: &'a str) -> Option<Text<'a>> {
    if node.is_missing() {
        return None;
    }
    let span = node.byte_range();
    Some(Text {
        text: source.get(span.clone())?,
        span,
    })
}
