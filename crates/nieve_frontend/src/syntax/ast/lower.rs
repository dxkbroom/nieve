use tree_sitter::Node;

use super::{
    Argument, Binding, BindingKind, Block, CollectionImpl, CollectionItem, Expr, Field, Function,
    ModuleImport, Parameter, ParameterLabel, SourceFile, Statement, Struct, Text, TypeName,
};

pub(in crate::syntax) fn lower<'a>(root: Node<'_>, source: &'a str) -> SourceFile<'a> {
    SourceFile {
        imports: children(root, "module_import", |node| module_import(node, source))
            .into_iter()
            .flatten()
            .collect(),
        functions: children(root, "function_declaration", |node| function(node, source)),
        structs: children(root, "struct_declaration", |node| Struct {
            span: node.byte_range(),
            public: node.child_by_field_name("visibility").is_some(),
            name: field(node, "name", source),
            fields: children(node, "struct_field", |field_node| Field {
                span: field_node.byte_range(),
                name: field(field_node, "name", source),
                ty: type_field(field_node, "type", source),
                mutable: mutable(field_node),
                default: expression_field(field_node, "default", source),
            }),
            initializers: children(node, "initializer_declaration", |node| {
                function(node, source)
            }),
        }),
        collection_impls: children(root, "collection_impl", |node| {
            Some(CollectionImpl {
                trait_name: field(node, "trait", source)?,
                target: field(node, "target", source)?,
                associated_types: children(node, "associated_type", |item| {
                    Some((
                        field(item, "name", source)?,
                        type_field(item, "value", source)?,
                    ))
                })
                .into_iter()
                .flatten()
                .collect(),
                constructor: function(node.child_by_field_name("constructor")?, source),
            })
        })
        .into_iter()
        .flatten()
        .collect(),
        constants: children(root, "const_declaration", |node| binding(node, source)),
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
        types: selector
            .child_by_field_name("category")
            .is_some_and(|node| node.kind() == "types"),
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
        error_type: type_field(node, "error_type", source),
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
        default: expression_field(node, "default", source),
    }
}

fn block<'a>(node: Node<'_>, source: &'a str) -> Block<'a> {
    let mut cursor = node.walk();
    let statements = node
        .named_children(&mut cursor)
        .filter_map(|child| match child.kind() {
            "let_statement" | "const_declaration" => {
                Some(Statement::Binding(binding(child, source)))
            }
            "assignment" => Some(Statement::Assignment {
                span: child.byte_range(),
                target: expression_field(child, "target", source),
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

fn mutable(node: Node<'_>) -> bool {
    node.child_by_field_name("mutability")
        .is_some_and(|node| node.kind() == "var")
}

fn binding<'a>(node: Node<'_>, source: &'a str) -> Binding<'a> {
    Binding {
        span: node.byte_range(),
        kind: match node.kind() {
            "const_declaration" => BindingKind::Const,
            _ if mutable(node) => BindingKind::Var,
            _ => BindingKind::Let,
        },
        name: field(node, "binding", source),
        ty: type_field(node, "type", source),
        value: expression_field(node, "value", source),
    }
}

fn expression_field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<Expr<'a>> {
    expression(node.child_by_field_name(name)?, source)
}

fn expression<'a>(node: Node<'_>, source: &'a str) -> Option<Expr<'a>> {
    match node.kind() {
        "identifier" => text(node, source).map(Expr::Name),
        "integer" => text(node, source).map(Expr::Integer),
        "float" => text(node, source).map(Expr::Float),
        "string" => text(node, source).map(Expr::String),
        "numeric_literal" => {
            let value = node.child_by_field_name("value")?;
            Some(Expr::NumericLiteral {
                span: node.byte_range(),
                target: field(node, "type", source)?,
                value: text(value, source)?,
                fractional: value.kind() == "float",
            })
        }
        "collection" | "typed_collection" => {
            let target = type_field(node, "type", source);
            let collection = node.child_by_field_name("value").unwrap_or(node);
            let mut cursor = collection.walk();
            let entries = collection.child_by_field_name("empty_entries").is_some()
                || collection
                    .named_children(&mut cursor)
                    .any(|child| child.kind() == "entry");
            let items = collection
                .named_children(&mut cursor)
                .filter_map(|child| {
                    if child.kind() == "entry" {
                        Some(CollectionItem {
                            key: Some(expression_field(child, "key", source)?),
                            value: expression_field(child, "value", source)?,
                        })
                    } else {
                        Some(CollectionItem {
                            key: None,
                            value: expression(child, source)?,
                        })
                    }
                })
                .collect();
            Some(Expr::Collection {
                span: node.byte_range(),
                target,
                entries,
                items,
            })
        }
        "boolean" => text(node, source).map(Expr::Boolean),
        "field_expression" => {
            let base = expression_field(node, "base", source)?;
            if let Some(name) = field(node, "name", source) {
                Some(Expr::Field {
                    span: node.byte_range(),
                    base: Box::new(base),
                    name,
                })
            } else {
                Some(base)
            }
        }
        "field_construction" => Some(Expr::Construct {
            span: node.byte_range(),
            arguments: arguments(node, source),
        }),
        "if_expression" => Some(Expr::If {
            span: node.byte_range(),
            condition: Box::new(expression_field(node, "condition", source)?),
            then_branch: Box::new(block(node.child_by_field_name("then")?, source)),
            else_branch: node
                .child_by_field_name("else")
                .map(|node| Box::new(block(node, source))),
        }),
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
                .map(|list| arguments(list, source))
                .unwrap_or_default(),
        }),
        _ => None,
    }
}

fn arguments<'a>(node: Node<'_>, source: &'a str) -> Vec<Argument<'a>> {
    children(node, "argument", |node| Argument {
        span: node.byte_range(),
        label: field(node, "label", source),
        value: expression_field(node, "value", source),
    })
}

fn children<T>(node: Node<'_>, kind: &str, lower: impl FnMut(Node<'_>) -> T) -> Vec<T> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == kind)
        .map(lower)
        .collect()
}

fn type_field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<TypeName<'a>> {
    type_name(node.child_by_field_name(name)?, source)
}

fn type_name<'a>(node: Node<'_>, source: &'a str) -> Option<TypeName<'a>> {
    Some(TypeName {
        name: field(node, "name", source)?,
        span: node.byte_range(),
        arguments: node
            .child_by_field_name("arguments")
            .map(|list| {
                children(list, "type_name", |child| type_name(child, source))
                    .into_iter()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default(),
    })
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
