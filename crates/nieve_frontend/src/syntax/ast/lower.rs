use tree_sitter::Node;

use super::{
    Argument, Block, Expr, Function, ModuleImport, Parameter, ParameterLabel, SourceFile,
    Statement, Text,
};

pub(in crate::syntax) fn lower<'a>(root: Node<'_>, source: &'a str) -> SourceFile<'a> {
    SourceFile {
        imports: children(root, "module_import", |node| module_import(node, source))
            .into_iter()
            .flatten()
            .collect(),
        functions: children(root, "function_declaration", |node| function(node, source)),
    }
}

fn module_import<'a>(node: Node<'_>, source: &'a str) -> Option<ModuleImport<'a>> {
    if node.has_error() {
        return None;
    }
    let module = node.child_by_field_name("module")?;
    let selector = node.child_by_field_name("selector")?;
    let path = children(module, "identifier", |child| text(child, source))
        .into_iter()
        .collect::<Option<_>>()?;
    let mut cursor = selector.walk();
    let members: Vec<_> = selector
        .children_by_field_name("member", &mut cursor)
        .map(|child| text(child, source))
        .collect::<Option<_>>()?;
    if members.is_empty() {
        return None;
    }
    Some(ModuleImport {
        span: node.byte_range(),
        module: module.byte_range(),
        path,
        members,
    })
}

fn function<'a>(node: Node<'_>, source: &'a str) -> Function<'a> {
    Function {
        span: node.byte_range(),
        public: node.child_by_field_name("visibility").is_some(),
        name: field(node, "name", source),
        type_parameters: node
            .child_by_field_name("type_parameters")
            .map(|list| {
                children(list, "identifier", |node| text(node, source))
                    .into_iter()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default(),
        parameters: node
            .child_by_field_name("parameters")
            .map(|list| children(list, "parameter", |node| parameter(node, source)))
            .unwrap_or_default(),
        return_type: type_field(node, "return_type", source),
        body: node
            .child_by_field_name("body")
            .map(|body| block(body, source)),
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

fn block<'a>(node: Node<'_>, source: &'a str) -> Block<'a> {
    let mut cursor = node.walk();
    let statements = node
        .named_children(&mut cursor)
        .filter_map(|child| match child.kind() {
            "let_statement" => Some(Statement::Let {
                span: child.byte_range(),
                binding: field(child, "binding", source),
                ty: type_field(child, "type", source),
                value: expression_field(child, "value", source),
            }),
            "expression_statement" => Some(Statement::Expression {
                span: child.byte_range(),
                value: expression_field(child, "value", source),
            }),
            _ => None,
        })
        .collect();
    Block {
        span: node.byte_range(),
        statements,
        tail: expression_field(node, "tail", source),
        scope_end: if node
            .children(&mut cursor)
            .last()
            .is_some_and(|brace| brace.is_missing())
        {
            let remaining = source[node.end_byte()..].trim_start();
            if remaining.is_empty() {
                source.len() + 1
            } else {
                source.len() - remaining.len()
            }
        } else {
            node.end_byte()
        },
    }
}

fn expression_field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<Expr<'a>> {
    expression(node.child_by_field_name(name)?, source)
}

fn expression<'a>(node: Node<'_>, source: &'a str) -> Option<Expr<'a>> {
    match node.kind() {
        "identifier" => text(node, source).map(Expr::Name),
        "integer" => text(node, source).map(Expr::Integer),
        "block" => Some(Expr::Block(Box::new(block(node, source)))),
        "call_expression" => Some(Expr::Call {
            span: node.byte_range(),
            callee: field(node, "callee", source),
            type_arguments: node.child_by_field_name("type_arguments").map(|list| {
                children(list, "type_name", |node| type_name(node, source))
                    .into_iter()
                    .flatten()
                    .collect()
            }),
            arguments: node
                .child_by_field_name("arguments")
                .map(|list| {
                    children(list, "argument", |node| Argument {
                        span: node.byte_range(),
                        label: field(node, "label", source),
                        value: expression_field(node, "value", source),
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
    type_name(node.child_by_field_name(name)?, source)
}

fn type_name<'a>(node: Node<'_>, source: &'a str) -> Option<Text<'a>> {
    text(node.named_child(0)?, source)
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
