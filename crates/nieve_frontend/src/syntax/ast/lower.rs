use tree_sitter::Node;

use super::{
    Annotation, Argument, Binding, BindingKind, Block, CollectionImpl, CollectionItem, Expr, Field,
    Function, Literal, ModuleImport, Name, Operation, OperationImpl, Parameter, ParameterLabel,
    SourceFile, Statement, Struct, Text, TypeDeclaration, TypeName,
};

pub(in crate::syntax) fn lower(root: Node<'_>, source: &str) -> SourceFile {
    SourceFile {
        operations: children(root, "operation_declaration", |node| {
            Some(Operation {
                name: field(node, "name", source)?,
                public: node.child_by_field_name("visibility").is_some(),
                annotations: annotations(node, source),
            })
        })
        .into_iter()
        .flatten()
        .collect(),
        operation_impls: children(root, "operation_impl", |node| operation_impl(node, source))
            .into_iter()
            .flatten()
            .collect(),
        types: children(root, "type_declaration", |node| {
            Some(TypeDeclaration {
                name: field(node, "name", source)?,
                parameters: type_parameters(node, source),
                target: type_field(node, "target", source),
                annotations: annotations(node, source),
            })
        })
        .into_iter()
        .flatten()
        .collect(),
        activations: children(root, "operation_activation", |node| {
            module_import(node, source)
        })
        .into_iter()
        .flatten()
        .collect(),
        exports: children(root, "core_directive", |node| module_import(node, source))
            .into_iter()
            .flatten()
            .collect(),
        literal_defaults: children(root, "core_directive", |node| {
            Some((
                field(node, "integer", source)?,
                field(node, "fractional", source)?,
            ))
        })
        .into_iter()
        .flatten()
        .next(),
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

fn module_import(node: Node<'_>, source: &str) -> Option<ModuleImport> {
    if node.has_error() {
        return None;
    }
    let module = node.child_by_field_name("module")?;
    let selector = node.child_by_field_name("selector");
    let alias = field(node, "alias", source);
    let path = children(module, "identifier", |child| text(child, source))
        .into_iter()
        .collect::<Option<_>>()?;
    let members: Vec<_> = if let Some(selector) = selector {
        let mut cursor = selector.walk();
        selector
            .children_by_field_name("member", &mut cursor)
            .map(|child| text(child, source))
            .collect::<Option<_>>()?
    } else {
        Vec::new()
    };
    if members.is_empty() && alias.is_none() {
        return None;
    }
    Some(ModuleImport {
        span: node.byte_range(),
        module: module.byte_range(),
        path,
        members,
        alias,
        types: selector
            .and_then(|node| node.child_by_field_name("category"))
            .is_some_and(|node| node.kind() == "types"),
    })
}

fn annotations(node: Node<'_>, source: &str) -> Vec<Annotation> {
    children(node, "annotation", |node| {
        let content = node.child_by_field_name("content")?;
        Some(Annotation {
            markdown: content.kind() == "markdown_literal",
            name: field(node, "name", source)?,
            content: literal(
                content.child_by_field_name("text").unwrap_or(content),
                source,
            )?,
        })
    })
    .into_iter()
    .flatten()
    .collect()
}

fn type_parameters(node: Node<'_>, source: &str) -> Vec<Text> {
    node.child_by_field_name("type_parameters")
        .map(|list| {
            children(list, "identifier", |node| text(node, source))
                .into_iter()
                .flatten()
                .collect()
        })
        .unwrap_or_default()
}

fn operation_impl(node: Node<'_>, source: &str) -> Option<OperationImpl> {
    let target = type_field(node, "target", source)?;
    Some(OperationImpl {
        name: field(node, "operation", source)?,
        functions: children(node, "operation_function", |item| {
            let mut function = function(item, source);
            function.public = node.child_by_field_name("visibility").is_some();
            function.type_parameters = type_parameters(node, source);
            function.parameters = children(item, "parameter", |arg| parameter(arg, source));
            if let Some(receiver) = field(item, "receiver", source) {
                function.parameters.insert(
                    0,
                    Parameter {
                        span: receiver.span.clone(),
                        external_label: ParameterLabel::Positional(receiver.clone()),
                        binding: Some(receiver),
                        ty: Some(target.clone()),
                        default: None,
                    },
                );
            }
            function
        }),
        target,
    })
}

fn function(node: Node<'_>, source: &str) -> Function {
    let mut cursor = node.walk();
    let header_start = node
        .children(&mut cursor)
        .find(|child| matches!(child.kind(), "pub" | "function" | "init"))
        .map_or(node.start_byte(), |child| child.start_byte());
    Function {
        header_start,
        annotations: annotations(node, source),
        span: node.byte_range(),
        public: node.child_by_field_name("visibility").is_some(),
        name: field(node, "name", source),
        type_parameters: type_parameters(node, source),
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

fn parameter(node: Node<'_>, source: &str) -> Parameter {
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

fn block(node: Node<'_>, source: &str) -> Block {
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

fn binding(node: Node<'_>, source: &str) -> Binding {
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

fn expression_field(node: Node<'_>, name: &str, source: &str) -> Option<Expr> {
    expression(node.child_by_field_name(name)?, source)
}

fn expression(node: Node<'_>, source: &str) -> Option<Expr> {
    match node.kind() {
        "identifier" => text(node, source).map(Expr::Name),
        "integer" => literal(node, source).map(Expr::Integer),
        "float" => literal(node, source).map(Expr::Float),
        "string" => literal(node, source).map(Expr::String),
        "numeric_literal" => {
            let value = node.child_by_field_name("value")?;
            Some(Expr::NumericLiteral {
                span: node.byte_range(),
                target: field(node, "type", source)?,
                value: literal(value, source)?,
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
        "boolean" => literal(node, source).map(Expr::Boolean),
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
        "pipeline_expression" => {
            let mut left = expression_field(node, "left", source)?;
            let mut cursor = node.walk();
            for stage_node in node.children_by_field_name("stage", &mut cursor) {
                let mut stage = expression(stage_node, source)?;
                if !has_placeholder(stage_node, source)
                    && let Expr::Call {
                        arguments,
                        callee: Some(callee),
                        ..
                    } = &mut stage
                {
                    let span = callee.span.end..callee.span.end;
                    arguments.insert(
                        0,
                        Argument {
                            span: span.clone(),
                            label: None,
                            value: Some(Expr::Name(Text {
                                text: Name::new("_"),
                                span,
                            })),
                        },
                    );
                }
                left = Expr::Pipeline {
                    span: node.start_byte()..stage_node.end_byte(),
                    left: Box::new(left),
                    stage: Box::new(stage),
                };
            }
            Some(left)
        }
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

fn has_placeholder(node: Node<'_>, source: &str) -> bool {
    if node.kind() == "pipeline_expression" {
        return node
            .child_by_field_name("left")
            .is_some_and(|left| has_placeholder(left, source));
    }
    if node.kind() == "identifier" {
        return source.get(node.byte_range()) == Some("_")
            && node
                .parent()
                .is_none_or(|parent| !["qualified_name", "type_name"].contains(&parent.kind()));
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .any(|child| has_placeholder(child, source))
}

fn arguments(node: Node<'_>, source: &str) -> Vec<Argument> {
    children(node, "argument", |node| {
        let label = field(node, "label", source);
        let value = expression_field(node, "value", source).map(|value| match value {
            Expr::Name(name) if label.is_some() && name.text == "default" => {
                Expr::DefaultArgument(name.span)
            }
            value => value,
        });
        Argument {
            span: node.byte_range(),
            label,
            value,
        }
    })
}

fn children<T>(node: Node<'_>, kind: &str, lower: impl FnMut(Node<'_>) -> T) -> Vec<T> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| child.kind() == kind)
        .map(lower)
        .collect()
}

fn type_field(node: Node<'_>, name: &str, source: &str) -> Option<TypeName> {
    type_name(node.child_by_field_name(name)?, source)
}

fn type_name(node: Node<'_>, source: &str) -> Option<TypeName> {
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

fn field(node: Node<'_>, name: &str, source: &str) -> Option<Text> {
    text(node.child_by_field_name(name)?, source)
}

fn text(node: Node<'_>, source: &str) -> Option<Text> {
    if node.is_missing() {
        return None;
    }
    let span = node.byte_range();
    Some(Text {
        text: Name::new(source.get(span.clone())?),
        span,
    })
}

fn literal(node: Node<'_>, source: &str) -> Option<Literal> {
    if node.is_missing() {
        return None;
    }
    let span = node.byte_range();
    Some(Literal {
        text: source.get(span.clone())?.into(),
        span,
    })
}
