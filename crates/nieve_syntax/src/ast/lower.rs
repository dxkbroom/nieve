use super::{
    AssociatedArgument, Constraint, Defer, EffectSpec, ForLoop, JumpKind, Trait, TraitImpl,
    WhileLoop,
};
use tree_sitter::Node;

use super::{
    Annotation, AnnotationContent, Argument, AttributeDeclaration, Binding, BindingKind, Block,
    CollectionImpl, CollectionItem, DollarKind, Enum, EnumField, EnumPayload, EnumVariant, Expr,
    Field, Function, InherentImpl, Item, Literal, MatchArm, ModuleImport, Name, Operation,
    OperationImpl, Parameter, ParameterLabel, Pattern, PatternArgument, PatternKind, SourceFile,
    Statement, Struct, Text, TypeDeclaration, TypeKind, TypeName,
};

pub(crate) fn lower(root: Node<'_>, source: &str) -> SourceFile {
    let mut file = SourceFile::default();
    for node in root.named_children(&mut root.walk()) {
        if let Some(item) = lower_item(node, source) {
            file.push_item(item);
        }
    }
    file
}

pub(crate) fn lower_item(node: Node<'_>, source: &str) -> Option<Item> {
    Some(match node.kind() {
        "operation_declaration" => Item::Operation(Operation {
            name: field(node, "name", source)?,
            public: node.child_by_field_name("visibility").is_some(),
            annotations: annotations(node, source),
        }),
        "operation_impl" => {
            let implementation = operation_impl(node, source)?;
            if trait_name(implementation.name.text) {
                Item::TraitImpl(TraitImpl {
                    annotations: annotations(node, source),
                    span: node.byte_range(),
                    public: node.child_by_field_name("visibility").is_some(),
                    type_parameters: type_parameters(node, source),
                    trait_type: named_type(implementation.name),
                    target: implementation.target,
                    constraints: Vec::new(),
                    associated_types: Vec::new(),
                    associated_effects: Vec::new(),
                    functions: implementation.functions,
                })
            } else {
                Item::OperationImpl(implementation)
            }
        }
        "trait_declaration" => Item::Trait(trait_declaration(node, source)?),
        "trait_impl" => Item::TraitImpl(trait_impl(node, source)?),
        "inherent_impl" => Item::InherentImpl(inherent_impl(node, source)?),
        "type_declaration" => Item::Type(TypeDeclaration {
            name: field(node, "name", source)?,
            public: node.child_by_field_name("visibility").is_some(),
            parameters: type_parameters(node, source),
            target: type_field(node, "target", source),
            annotations: annotations(node, source),
        }),
        "attribute_declaration" => Item::Attribute(AttributeDeclaration {
            header_end: node
                .child_by_field_name("body")
                .map_or(node.end_byte(), |body| body.start_byte()),
            name: field(node, "name", source)?,
            public: node.child_by_field_name("visibility").is_some(),
            type_parameters: type_parameters(node, source),
            parameters: children(
                node.child_by_field_name("parameters")?,
                "parameter",
                |node| parameter(node, source),
            ),
            return_type: type_field(node, "return_type", source),
            body: node
                .child_by_field_name("body")
                .map(|node| block(node, source)),
            annotations: annotations(node, source),
        }),
        "inner_annotation" => inner_annotation(node, source)?,
        "function_declaration" => Item::Function(function(node, source)),
        "struct_declaration" => Item::Struct(Struct {
            span: node.byte_range(),
            annotations: annotations(node, source),
            public: node.child_by_field_name("visibility").is_some(),
            name: field(node, "name", source),
            type_parameters: type_parameters(node, source),
            fields: children(node, "struct_field", |field_node| Field {
                annotations: annotations(field_node, source),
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
        "enum_declaration" => Item::Enum(Enum {
            span: node.byte_range(),
            annotations: annotations(node, source),
            public: node.child_by_field_name("visibility").is_some(),
            name: field(node, "name", source),
            type_parameters: type_parameters(node, source),
            variants: children(node, "enum_variant", |variant| {
                enum_variant(variant, source)
            }),
        }),
        "collection_impl" => {
            let name = field(node, "trait", source)?;
            let target = field(node, "target", source)?;
            let constructor = node.child_by_field_name("constructor")?;
            if matches!(name.text.as_str(), "FromElements" | "FromEntries")
                || field(constructor, "name", source).is_some_and(|name| {
                    matches!(name.text.as_str(), "from_elements" | "from_entries")
                })
            {
                Item::CollectionImpl(CollectionImpl {
                    annotations: annotations(node, source),
                    trait_name: name,
                    target,
                    associated_types: associated_types(node, source),
                    constructor: function(constructor, source),
                })
            } else {
                let target = named_type(target);
                let method = method_function(constructor, source, &target, &[]);
                Item::TraitImpl(TraitImpl {
                    annotations: annotations(node, source),
                    span: node.byte_range(),
                    public: false,
                    type_parameters: Vec::new(),
                    target,
                    trait_type: named_type(name),
                    constraints: Vec::new(),
                    associated_types: associated_types(node, source),
                    associated_effects: Vec::new(),
                    functions: vec![method],
                })
            }
        }
        "const_declaration" => Item::Constant(binding(node, source)),
        _ => return None,
    })
}

fn inner_annotation(node: Node<'_>, source: &str) -> Option<Item> {
    if node.has_error() || crate::project::directive(node, source).is_some() {
        return None;
    }
    let annotation = annotation(node, source)?;
    let path = annotation
        .name
        .text
        .as_str()
        .split("::")
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("::");
    let import = match path.as_str() {
        "scope::import" => module_import(node, source, true).map(Item::Import),
        "scope::export" => module_import(node, source, false).map(Item::Export),
        "scope::operations" => module_import(node, source, false).map(Item::Activation),
        _ => None,
    };
    Some(import.unwrap_or_else(|| {
        Item::InnerAnnotation(super::InnerAnnotation {
            annotation,
            arguments_end: node
                .child_by_field_name("arguments")
                .and_then(|args| args.child_by_field_name("close"))
                .map_or(node.end_byte(), |close| close.start_byte()),
        })
    }))
}

fn module_import(node: Node<'_>, source: &str, allow_alias: bool) -> Option<ModuleImport> {
    let list = node.child_by_field_name("arguments")?;
    let mut cursor = list.walk();
    let arguments: Vec<_> = list
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument")
        .collect();
    let [module_argument, selector] = arguments.as_slice() else {
        return None;
    };
    if module_argument.child_by_field_name("label").is_some() {
        return None;
    }
    let module = module_argument.child_by_field_name("value")?;
    let path = match module.kind() {
        "identifier" => vec![text(module, source)?],
        "qualified_name" => children(module, "identifier", |child| text(child, source))
            .into_iter()
            .collect::<Option<_>>()?,
        _ => return None,
    };
    let label = field(*selector, "label", source)?;
    let value = selector.child_by_field_name("value")?;
    let (members, alias, types) = match label.text.as_str() {
        "as" if allow_alias && value.kind() == "identifier" => {
            (Vec::new(), text(value, source), false)
        }
        "members" | "types" if value.kind() == "collection" => {
            let mut cursor = value.walk();
            let members = value
                .named_children(&mut cursor)
                .filter(|node| node.kind() != "comment")
                .map(|node| {
                    (node.kind() == "identifier")
                        .then(|| text(node, source))
                        .flatten()
                })
                .collect::<Option<Vec<_>>>()?;
            if members.is_empty() || value.child_by_field_name("empty_entries").is_some() {
                return None;
            }
            (members, None, label.text == "types")
        }
        _ => return None,
    };
    Some(ModuleImport {
        span: node.byte_range(),
        module: module.byte_range(),
        path,
        members,
        alias,
        types,
    })
}

fn annotations(node: Node<'_>, source: &str) -> Vec<Annotation> {
    children(node, "annotation", |node| annotation(node, source))
        .into_iter()
        .flatten()
        .collect()
}

fn annotation(node: Node<'_>, source: &str) -> Option<Annotation> {
    node.child_by_field_name("close")?;
    let name = field(node, "name", source)?;
    let arguments = node
        .child_by_field_name("arguments")
        .map(|list| arguments(list, source))
        .unwrap_or_default();
    let content = match arguments.as_slice() {
        [
            Argument {
                label: None,
                value: Some(Expr::String(value)),
                ..
            },
        ] => AnnotationContent::String(value.clone()),
        [
            Argument {
                label: None,
                value: Some(Expr::Markdown(value)),
                ..
            },
        ] => AnnotationContent::Markdown(value.clone()),
        _ => AnnotationContent::Arguments(arguments),
    };
    Some(Annotation { name, content })
}

fn enum_variant(node: Node<'_>, source: &str) -> EnumVariant {
    let payload = if let Some(payload) = type_field(node, "payload", source) {
        EnumPayload::Positional(Some(payload))
    } else if has_child_kind(node, "{") {
        EnumPayload::Named(children(node, "enum_field", |field_node| EnumField {
            annotations: annotations(field_node, source),
            span: field_node.byte_range(),
            name: field(field_node, "name", source),
            ty: type_field(field_node, "type", source),
        }))
    } else {
        EnumPayload::Unit
    };
    EnumVariant {
        annotations: annotations(node, source),
        span: node.byte_range(),
        name: field(node, "name", source),
        payload,
    }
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

fn inherent_impl(node: Node<'_>, source: &str) -> Option<InherentImpl> {
    let target = type_field(node, "target", source)?;
    let type_parameters = type_parameters(node, source);
    Some(InherentImpl {
        span: node.byte_range(),
        public: node.child_by_field_name("visibility").is_some(),
        type_parameters: type_parameters.clone(),
        functions: children(node, "function_declaration", |item| {
            method_function(item, source, &target, &type_parameters)
        }),
        target,
        annotations: annotations(node, source),
    })
}

fn trait_name(name: Name) -> bool {
    name.as_str()
        .rsplit("::")
        .next()
        .is_some_and(|last| last.starts_with(|character: char| character.is_ascii_uppercase()))
}

fn named_type(name: Text) -> TypeName {
    TypeName {
        span: name.span.clone(),
        kind: TypeKind::Named {
            name,
            arguments: Vec::new(),
            associated: Vec::new(),
        },
    }
}

fn trait_declaration(node: Node<'_>, source: &str) -> Option<Trait> {
    let name = field(node, "name", source)?;
    let self_type = named_type(Text {
        text: Name::new("Self"),
        span: name.span.clone(),
    });
    let parameters = type_parameters(node, source);
    Some(Trait {
        span: node.byte_range(),
        name,
        public: node.child_by_field_name("visibility").is_some(),
        parents: node
            .child_by_field_name("parents")
            .map(|list| {
                children(list, "type_name", |node| type_name(node, source))
                    .into_iter()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default(),
        associated_types: children(node, "associated_type_declaration", |item| {
            Some((
                field(item, "name", source)?,
                type_field(item, "bound", source),
            ))
        })
        .into_iter()
        .flatten()
        .collect(),
        associated_effects: children(node, "associated_effect_declaration", |item| {
            field(item, "name", source)
        })
        .into_iter()
        .flatten()
        .collect(),
        methods: children(node, "trait_method", |item| {
            method_function(item, source, &self_type, &parameters)
        }),
        type_parameters: parameters,
        annotations: annotations(node, source),
    })
}

fn trait_impl(node: Node<'_>, source: &str) -> Option<TraitImpl> {
    let target = type_field(node, "target", source)?;
    let parameters = type_parameters(node, source);
    let constraints = constraints(node, source);
    Some(TraitImpl {
        annotations: annotations(node, source),
        span: node.byte_range(),
        public: node.child_by_field_name("visibility").is_some(),
        associated_types: associated_types(node, source),
        associated_effects: children(node, "associated_effect", |item| {
            Some((
                field(item, "name", source)?,
                item.child_by_field_name("value")
                    .map(|value| effect_spec(value, source)),
            ))
        })
        .into_iter()
        .flatten()
        .collect(),
        functions: children(node, "function_declaration", |item| {
            let mut method = method_function(item, source, &target, &parameters);
            method.constraints.splice(0..0, constraints.iter().cloned());
            method
        }),
        type_parameters: parameters,
        target,
        trait_type: type_field(node, "trait", source)?,
        constraints,
    })
}

fn associated_types(node: Node<'_>, source: &str) -> Vec<(Text, TypeName)> {
    children(node, "associated_type", |item| {
        Some((
            field(item, "name", source)?,
            type_field(item, "value", source)?,
        ))
    })
    .into_iter()
    .flatten()
    .collect()
}

fn effect_spec(node: Node<'_>, source: &str) -> EffectSpec {
    let mut cursor = node.walk();
    let set = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "effect_set")
        .unwrap_or(node);
    EffectSpec {
        span: node.byte_range(),
        suspends: set.child_by_field_name("suspends").is_some(),
        errors: type_field(set, "errors", source),
        projection: node
            .child_by_field_name("projection")
            .filter(|projection| projection.kind() != "incomplete_effect_projection")
            .and_then(|projection| text(projection, source)),
    }
}

fn constraints(node: Node<'_>, source: &str) -> Vec<Constraint> {
    node.child_by_field_name("constraints")
        .map(|list| {
            children(list, "constraint", |item| {
                Some(Constraint {
                    subject: field(item, "subject", source)?,
                    bound: type_field(item, "bound", source)?,
                })
            })
            .into_iter()
            .flatten()
            .collect()
        })
        .unwrap_or_default()
}

fn method_function(
    node: Node<'_>,
    source: &str,
    target: &TypeName,
    impl_parameters: &[Text],
) -> Function {
    let mut function = function(node, source);
    let mut parameters = impl_parameters.to_vec();
    for parameter in function.type_parameters {
        if parameters
            .iter()
            .all(|existing| existing.text != parameter.text)
        {
            parameters.push(parameter);
        }
    }
    function.type_parameters = parameters;
    if let Some(receiver) = function.parameters.first_mut()
        && receiver
            .binding
            .as_ref()
            .is_some_and(|binding| binding.text == "self")
        && receiver.ty.is_none()
    {
        receiver.ty = Some(target.clone());
    }
    function
}

fn operation_impl(node: Node<'_>, source: &str) -> Option<OperationImpl> {
    let target = type_field(node, "target", source)?;
    Some(OperationImpl {
        annotations: annotations(node, source),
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
                        annotations: Vec::new(),
                        span: receiver.span.clone(),
                        mutable: item.child_by_field_name("mode").is_some(),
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
        effects: node
            .child_by_field_name("effects")
            .map(|spec| effect_spec(spec, source)),
        constraints: constraints(node, source),
        body: node
            .child_by_field_name("body")
            .map(|body| block(body, source)),
    }
}

fn parameter(node: Node<'_>, source: &str) -> Parameter {
    if let Some(receiver) = field(node, "receiver", source) {
        return Parameter {
            annotations: annotations(node, source),
            span: node.byte_range(),
            mutable: node.child_by_field_name("mode").is_some(),
            external_label: ParameterLabel::Positional(receiver.clone()),
            binding: Some(receiver),
            ty: None,
            default: None,
        };
    }
    let external_label = match field(node, "external_label", source) {
        Some(label) if label.text == "_" => ParameterLabel::Positional(label),
        Some(label) => ParameterLabel::Named(label),
        None => ParameterLabel::Implicit,
    };
    Parameter {
        annotations: annotations(node, source),
        span: node.byte_range(),
        mutable: node.child_by_field_name("mode").is_some(),
        external_label,
        binding: field(node, "binding", source),
        ty: type_field(node, "type", source),
        default: expression_field(node, "default", source),
    }
}

fn block(node: Node<'_>, source: &str) -> Block {
    let mut cursor = node.walk();
    let mut pending = Vec::new();
    let mut statement_annotations = Vec::new();
    let statements = node
        .named_children(&mut cursor)
        .filter_map(|child| {
            if child.kind() == "annotation" {
                pending.extend(annotation(child, source));
                return None;
            }
            let statement = match child.kind() {
                "let_statement" | "const_declaration" => {
                    Some(Statement::Binding(binding(child, source)))
                }
                "defer_statement" => {
                    let body = child.child_by_field_name("body")?;
                    Some(Statement::Defer(Defer {
                        span: child.byte_range(),
                        exit: field(body, "exit", source),
                        body: Box::new(block(body, source)),
                    }))
                }
                "while_statement" => {
                    let (condition, pattern) = condition(child, source);
                    Some(Statement::While(WhileLoop {
                        span: child.byte_range(),
                        label: field(child, "label", source),
                        condition,
                        pattern,
                        body: Box::new(block(child.child_by_field_name("body")?, source)),
                    }))
                }
                "for_statement" => Some(Statement::For(ForLoop {
                    span: child.byte_range(),
                    label: field(child, "label", source),
                    pattern: pattern(child.child_by_field_name("pattern")?, source),
                    iterable: expression_field(child, "iterable", source),
                    body: Box::new(block(child.child_by_field_name("body")?, source)),
                })),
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
            }?;
            if !pending.is_empty() {
                statement_annotations.push((child.byte_range(), std::mem::take(&mut pending)));
            }
            Some(statement)
        })
        .collect();
    Block {
        statement_annotations,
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
        annotations: annotations(node, source),
        span: node.byte_range(),
        kind: match node.kind() {
            "const_declaration" => BindingKind::Const,
            _ if mutable(node) => BindingKind::Var,
            _ => BindingKind::Let,
        },
        public: node.child_by_field_name("visibility").is_some(),
        name: field(node, "binding", source),
        ty: type_field(node, "type", source),
        value: expression_field(node, "value", source),
        pattern: node
            .child_by_field_name("pattern")
            .and_then(|node| pattern(node, source)),
        else_branch: node
            .child_by_field_name("else")
            .map(|node| Box::new(block(node, source))),
    }
}

fn condition(node: Node<'_>, source: &str) -> (Option<Expr>, Option<Pattern>) {
    let Some(node) = node.child_by_field_name("condition") else {
        return (None, None);
    };
    if node.kind() == "binding_condition" {
        (
            expression_field(node, "value", source),
            node.child_by_field_name("pattern")
                .and_then(|node| pattern(node, source)),
        )
    } else {
        (expression(node, source), None)
    }
}

fn expression_field(node: Node<'_>, name: &str, source: &str) -> Option<Expr> {
    expression(node.child_by_field_name(name)?, source)
}

fn expression(node: Node<'_>, source: &str) -> Option<Expr> {
    match node.kind() {
        "identifier" | "self" | "qualified_name" => text(node, source).map(Expr::Name),
        "integer" => literal(node, source).map(Expr::Integer),
        "float" => literal(node, source).map(Expr::Float),
        "string" => literal(node, source).map(Expr::String),
        "markdown_literal" => {
            literal(node.child_by_field_name("text")?, source).map(Expr::Markdown)
        }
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
        "unit" => Some(Expr::Unit(node.byte_range())),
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
        "variant_shorthand" => {
            let name_node = node.child_by_field_name("name");
            let name = match name_node.and_then(|node| text(node, source)) {
                Some(name) => name,
                None => {
                    // Recover a bare `.` so analysis can still record the expected enum.
                    let start = name_node
                        .map(|node| node.start_byte())
                        .unwrap_or_else(|| node.start_byte().saturating_add(1));
                    Text {
                        text: Name::new(""),
                        span: start..start,
                    }
                }
            };
            Some(Expr::VariantShorthand {
                span: node.byte_range(),
                name,
                type_arguments: node.child_by_field_name("type_arguments").map(|list| {
                    children(list, "type_name", |node| type_name(node, source))
                        .into_iter()
                        .flatten()
                        .collect()
                }),
                arguments: node
                    .child_by_field_name("arguments")
                    .map(|list| arguments(list, source)),
            })
        }
        "field_construction" => Some(Expr::Construct {
            span: node.byte_range(),
            arguments: arguments(node, source),
        }),
        "reference_argument" => Some(Expr::Borrow {
            span: node.byte_range(),
            target: Box::new(expression_field(node, "target", source)?),
        }),
        "jump_expression" => {
            let kind = match node.child_by_field_name("kind")?.kind() {
                "break" => JumpKind::Break,
                "continue" => JumpKind::Continue,
                "return" => JumpKind::Return,
                "give" => JumpKind::Give,
                _ => return None,
            };
            Some(Expr::Jump {
                span: node.byte_range(),
                kind,
                label: field(node, "label", source),
                value: expression_field(node, "value", source).map(Box::new),
            })
        }
        "match_expression" => Some(Expr::Match {
            span: node.byte_range(),
            scrutinee: Box::new(expression_field(node, "scrutinee", source)?),
            arms: children(node, "match_arm", |arm| MatchArm {
                annotations: annotations(arm, source),
                span: arm.byte_range(),
                pattern: arm
                    .child_by_field_name("pattern")
                    .and_then(|node| pattern(node, source)),
                guard: expression_field(arm, "guard", source),
                value: expression_field(arm, "value", source),
            }),
        }),
        "if_expression" => {
            let (condition, pattern) = condition(node, source);
            Some(Expr::If {
                span: node.byte_range(),
                condition: Box::new(condition?),
                pattern,
                then_branch: Box::new(block(node.child_by_field_name("then")?, source)),
                else_branch: node.child_by_field_name("else").map(|branch| {
                    // An else-if is the tail expression of an implicit else block.
                    Box::new(if branch.kind() == "if_expression" {
                        Block {
                            statement_annotations: Vec::new(),
                            span: branch.byte_range(),
                            statements: Vec::new(),
                            tail: expression(branch, source),
                            scope_end: branch.end_byte(),
                        }
                    } else {
                        block(branch, source)
                    })
                }),
            })
        }
        "block" => Some(Expr::Block(Box::new(block(node, source)))),
        "lambda_expression" => Some(Expr::Lambda {
            annotations: annotations(node, source),
            span: node.byte_range(),
            parameters: node
                .child_by_field_name("parameters")
                .map(|list| children(list, "lambda_parameter", |child| parameter(child, source)))
                .unwrap_or_default(),
            body: Box::new(block(node, source)),
        }),
        "implicit_parameter" | "pipeline_topic" | "partial_hole" => {
            dollar(node, source).map(|(span, kind)| Expr::Dollar { span, kind })
        }
        "pipeline_expression" | "composition_expression" => {
            let mut left = expression_field(node, "left", source)?;
            let mut cursor = node.walk();
            for stage_node in node.children_by_field_name("stage", &mut cursor) {
                let stage = expression(stage_node, source)?;
                let span = node.start_byte()..stage_node.end_byte();
                left = if node.kind() == "composition_expression" {
                    Expr::Compose {
                        span,
                        left: Box::new(left),
                        stage: Box::new(stage),
                    }
                } else {
                    Expr::Pipeline {
                        span,
                        left: Box::new(left),
                        stage: Box::new(stage),
                    }
                };
            }
            Some(left)
        }
        "call_expression" => call_expression(node, source),
        _ => None,
    }
}

fn call_expression(node: Node<'_>, source: &str) -> Option<Expr> {
    let type_arguments = node.child_by_field_name("type_arguments").map(|list| {
        children(list, "type_name", |node| type_name(node, source))
            .into_iter()
            .flatten()
            .collect()
    });
    let mut args = node
        .child_by_field_name("arguments")
        .map(|list| arguments(list, source))
        .unwrap_or_default();
    if let Some(trailing) = node
        .child_by_field_name("trailing_lambda")
        .and_then(|lambda| expression(lambda, source))
    {
        args.push(Argument {
            span: expression_range(&trailing),
            label: None,
            value: Some(trailing),
        });
    }
    let callee_node = node.child_by_field_name("callee")?;
    if callee_node.kind() == "call_expression" {
        let inner = expression(callee_node, source)?;
        if let Expr::Call {
            mut span,
            callee,
            type_arguments: inner_types,
            arguments: mut inner_args,
        }
        | Expr::PartialApply {
            mut span,
            callee,
            type_arguments: inner_types,
            arguments: mut inner_args,
        } = inner
        {
            span.end = node.end_byte();
            inner_args.extend(args);
            return Some(call_or_partial(
                span,
                callee,
                type_arguments.or(inner_types),
                inner_args,
            ));
        }
        return Some(call_or_partial(
            node.byte_range(),
            Some(Box::new(inner)),
            type_arguments,
            args,
        ));
    }
    Some(call_or_partial(
        node.byte_range(),
        call_callee(callee_node, source),
        type_arguments,
        args,
    ))
}

fn call_or_partial(
    span: std::ops::Range<usize>,
    callee: Option<Box<Expr>>,
    type_arguments: Option<Vec<TypeName>>,
    arguments: Vec<Argument>,
) -> Expr {
    if arguments.iter().any(Argument::is_partial_hole) {
        Expr::PartialApply {
            span,
            callee,
            type_arguments,
            arguments,
        }
    } else {
        Expr::Call {
            span,
            callee,
            type_arguments,
            arguments,
        }
    }
}

fn call_callee(node: Node<'_>, source: &str) -> Option<Box<Expr>> {
    match node.kind() {
        "field_expression" => expression(node, source),
        _ => text(node, source).map(Expr::Name),
    }
    .map(Box::new)
}

fn dollar(node: Node<'_>, source: &str) -> Option<(std::ops::Range<usize>, DollarKind)> {
    let span = node.byte_range();
    let kind = match node.kind() {
        "partial_hole" => DollarKind::Hole,
        "pipeline_topic" => DollarKind::Topic,
        "implicit_parameter" => {
            let index = source
                .get(span.clone())?
                .strip_prefix('$')?
                .parse::<u32>()
                .ok()?;
            DollarKind::Implicit(index)
        }
        _ => return None,
    };
    Some((span, kind))
}

fn expression_range(expression: &Expr) -> std::ops::Range<usize> {
    match expression {
        Expr::Name(name) => name.span.clone(),
        Expr::DefaultArgument(span)
        | Expr::Unit(span)
        | Expr::Pipeline { span, .. }
        | Expr::Compose { span, .. }
        | Expr::Dollar { span, .. } => span.clone(),
        Expr::Integer(value)
        | Expr::Float(value)
        | Expr::String(value)
        | Expr::Markdown(value)
        | Expr::Boolean(value) => value.span.clone(),
        Expr::Block(block) => block.span.clone(),
        Expr::Lambda { span, .. }
        | Expr::Collection { span, .. }
        | Expr::NumericLiteral { span, .. }
        | Expr::Call { span, .. }
        | Expr::PartialApply { span, .. }
        | Expr::Field { span, .. }
        | Expr::Construct { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Jump { span, .. }
        | Expr::Match { span, .. }
        | Expr::If { span, .. }
        | Expr::VariantShorthand { span, .. } => span.clone(),
    }
}

fn pattern(node: Node<'_>, source: &str) -> Option<Pattern> {
    let value = node.child_by_field_name("value")?;
    let kind = match value.kind() {
        "_" => PatternKind::Wildcard,
        "identifier" => PatternKind::Bind(text(value, source)?),
        "pattern_path" => PatternKind::Path(text(value, source)?),
        "unit" => PatternKind::Unit,
        "boolean" => PatternKind::Boolean(source.get(value.byte_range())? == "true"),
        "integer" => PatternKind::Integer(literal(value, source)?),
        "string" => PatternKind::String(literal(value, source)?),
        "constructor_pattern" => {
            let arguments = value.child_by_field_name("arguments");
            let dot = value.child_by_field_name("dot");
            let name = field(value, "name", source).or_else(|| {
                let end = dot?.end_byte();
                Some(Text {
                    text: Name::new(""),
                    span: end..end,
                })
            })?;
            PatternKind::Constructor {
                name,
                shorthand: dot.is_some(),
                arguments_span: arguments.map(|node| node.byte_range()),
                arguments_open: arguments
                    .is_some_and(|node| node.child_by_field_name("close").is_none()),
                rest: arguments.is_some_and(|args| args.child_by_field_name("rest").is_some()),
                arguments: arguments.map(|args| {
                    children(args, "pattern_argument", |argument| {
                        let label = field(argument, "label", source);
                        let nested = match argument.child_by_field_name("pattern") {
                            Some(node) => pattern(node, source),
                            None => label.clone().map(|name| Pattern {
                                span: name.span.clone(),
                                kind: PatternKind::Bind(name),
                                alias: None,
                            }),
                        };
                        PatternArgument {
                            span: argument.byte_range(),
                            label,
                            pattern: nested,
                        }
                    })
                }),
            }
        }
        _ => return None,
    };
    Some(Pattern {
        span: node.byte_range(),
        kind,
        alias: field(node, "binding", source),
    })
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

fn has_child_kind(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|child| child.kind() == kind)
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
    let span = node.byte_range();
    if let Some(left) = node.child_by_field_name("left") {
        let right = node.child_by_field_name("right")?;
        let mut members = Vec::new();
        flatten_union(type_name(left, source)?, &mut members);
        flatten_union(type_name(right, source)?, &mut members);
        return Some(TypeName {
            span,
            kind: TypeKind::Union { members },
        });
    }
    if node.child_by_field_name("parameters").is_some() {
        return Some(TypeName {
            span,
            kind: TypeKind::Function {
                annotations: annotations(node, source),
                parameters: node
                    .child_by_field_name("parameters")
                    .map(|list| children(list, "parameter", |child| parameter(child, source)))
                    .unwrap_or_default(),
                return_type: type_field(node, "return_type", source).map(Box::new),
                error_type: type_field(node, "error_type", source).map(Box::new),
                effects: node
                    .child_by_field_name("effects")
                    .map(|spec| Box::new(effect_spec(spec, source))),
            },
        });
    }
    let name = field(node, "name", source)?;
    let list = node.child_by_field_name("arguments");
    let mut ty = named_type(name);
    ty.span = span;
    let TypeKind::Named {
        arguments,
        associated,
        ..
    } = &mut ty.kind
    else {
        unreachable!();
    };
    if let Some(list) = list {
        arguments.extend(
            children(list, "type_name", |child| type_name(child, source))
                .into_iter()
                .flatten(),
        );
        associated.extend(
            children(list, "trait_argument", |argument| {
                let name = field(argument, "name", source)?;
                let value = argument.child_by_field_name("value")?;
                let value = if value.kind() == "effect_set" {
                    AssociatedArgument::Effect(effect_spec(value, source))
                } else {
                    AssociatedArgument::Type(type_name(value, source)?)
                };
                Some((name, value))
            })
            .into_iter()
            .flatten(),
        );
    }
    Some(ty)
}

fn flatten_union(ty: TypeName, members: &mut Vec<TypeName>) {
    match ty.kind {
        TypeKind::Union { members: nested } => {
            for member in nested {
                flatten_union(member, members);
            }
        }
        kind => members.push(TypeName {
            span: ty.span,
            kind,
        }),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;
    use indoc::indoc;

    fn ast(source: &str) -> SourceFile {
        let parsed = parse(source).unwrap();
        assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
        parsed.ast(source)
    }

    #[test]
    fn lowers_inherent_impl_methods_and_associated_functions() {
        let source = indoc! {r#"
            struct User { name: String }
            impl User {
                function new(_ name: String) -> User { User(name: name) }
            }
            impl<T> Box<T> {
                function wrap(_ value: T) -> Box<T> { Box(value: value) }
                function get(self) -> T { self.value }
            }
        "#};
        let file = ast(source);
        assert_eq!(file.inherent_impls.len(), 2);
        assert_eq!(file.operation_impls.len(), 0);
        assert_eq!(file.collection_impls.len(), 0);
        let user = &file.inherent_impls[0];
        assert_eq!(user.target.named().unwrap().0.text.as_str(), "User");
        assert_eq!(user.functions.len(), 1);
        assert_eq!(
            user.functions[0].name.as_ref().unwrap().text.as_str(),
            "new"
        );
        assert_eq!(user.functions[0].parameters.len(), 1);
        let boxed = &file.inherent_impls[1];
        assert_eq!(boxed.type_parameters[0].text.as_str(), "T");
        assert_eq!(boxed.target.named().unwrap().0.text.as_str(), "Box");
        assert_eq!(boxed.functions.len(), 2);
        let get = &boxed.functions[1];
        assert_eq!(get.parameters.len(), 1);
        let receiver = &get.parameters[0];
        assert_eq!(receiver.binding.as_ref().unwrap().text.as_str(), "self");
        assert_eq!(
            receiver
                .ty
                .as_ref()
                .unwrap()
                .named()
                .unwrap()
                .0
                .text
                .as_str(),
            "Box"
        );
        match get.body.as_ref().unwrap().tail.as_ref().unwrap() {
            Expr::Field { name, base, .. } => {
                assert_eq!(name.text.as_str(), "value");
                match base.as_ref() {
                    Expr::Name(name) => assert_eq!(name.text.as_str(), "self"),
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn lowers_method_calls_with_labels_and_type_arguments() {
        let source = indoc! {r#"
            function show(user: User) -> String {
                user.display_name()
            }
            function mapped(values: List<Int>) -> List<String> {
                values.map<String>(label: "n")
            }
        "#};
        let file = ast(source);
        match file.functions[0]
            .body
            .as_ref()
            .unwrap()
            .tail
            .as_ref()
            .unwrap()
        {
            Expr::Call {
                callee: Some(callee),
                arguments,
                ..
            } => {
                assert!(arguments.is_empty());
                match callee.as_ref() {
                    Expr::Field { name, base, .. } => {
                        assert_eq!(name.text.as_str(), "display_name");
                        match base.as_ref() {
                            Expr::Name(name) => assert_eq!(name.text.as_str(), "user"),
                            other => panic!("{other:?}"),
                        }
                    }
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
        match file.functions[1]
            .body
            .as_ref()
            .unwrap()
            .tail
            .as_ref()
            .unwrap()
        {
            Expr::Call {
                callee: Some(callee),
                type_arguments: Some(types),
                arguments,
                ..
            } => {
                assert_eq!(types[0].named().unwrap().0.text.as_str(), "String");
                assert_eq!(arguments[0].label.as_ref().unwrap().text.as_str(), "label");
                match callee.as_ref() {
                    Expr::Field { name, .. } => assert_eq!(name.text.as_str(), "map"),
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn keeps_bare_field_access() {
        let source = "function name(user: User) -> String { user.name }\n";
        let file = ast(source);
        match file.functions[0]
            .body
            .as_ref()
            .unwrap()
            .tail
            .as_ref()
            .unwrap()
        {
            Expr::Field { name, .. } => assert_eq!(name.text.as_str(), "name"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn does_not_parse_operation_impls_as_inherent() {
        let source = indoc! {r#"
            pub impl nv::op::get for List<Int> {
                function get(self, at index: Int) -> Option<Int>;
            }
            impl FromElements for Readings {
                type Element = Int;
                function from_elements(_ values: List<Element>) -> Self {
                    Readings(values: values)
                }
            }
            impl User {
                function display_name(self) -> String { self.name }
            }
        "#};
        let file = ast(source);
        assert_eq!(file.operation_impls.len(), 1);
        assert_eq!(file.collection_impls.len(), 1);
        assert_eq!(file.inherent_impls.len(), 1);
        assert_eq!(file.operation_impls[0].name.text.as_str(), "nv::op::get");
        assert_eq!(
            file.collection_impls[0].trait_name.text.as_str(),
            "FromElements"
        );
        assert_eq!(
            file.inherent_impls[0]
                .target
                .named()
                .unwrap()
                .0
                .text
                .as_str(),
            "User"
        );
    }

    #[test]
    fn recovers_an_incomplete_method_call_without_dropping_the_next_function() {
        let source = indoc! {r#"
            function show(user: User) -> String {
                user.display_name(
            }

            function later() -> Int { 1 }
        "#};
        let parsed = parse(source).unwrap();
        assert!(parsed.root().has_error());
        let file = parsed.ast(source);
        assert_eq!(file.functions.len(), 2);
        assert_eq!(
            file.functions[1].name.as_ref().unwrap().text.as_str(),
            "later"
        );
        assert!(!parsed.syntax_diagnostics().is_empty());
    }
}

#[cfg(test)]
mod annotation_tests {
    use indoc::indoc;

    use crate::{
        ast::{AnnotationContent, Expr},
        parse,
    };

    #[test]
    fn annotation_arguments_use_the_expression_grammar() {
        let source = indoc! {r#"
            #[sample(items: [1, 2], text: #:md("Notes"))]
            function f() -> Unit { () }
        "#};
        let parsed = parse(source).unwrap();
        assert!(parsed.syntax_diagnostics().is_empty());
        let ast = parsed.ast(source);
        let AnnotationContent::Arguments(arguments) = &ast.functions[0].annotations[0].content
        else {
            panic!("expected two annotation arguments");
        };
        assert_eq!(arguments.len(), 2);
        assert!(matches!(arguments[0].value, Some(Expr::Collection { .. })));
        assert!(matches!(arguments[1].value, Some(Expr::Markdown(_))));
    }

    #[test]
    fn lowers_the_attribute_signature_and_body() {
        let source = indoc! {r#"
            pub attribute sample<T>(_ value: T) -> T { value }
        "#};
        let parsed = parse(source).unwrap();
        assert!(parsed.syntax_diagnostics().is_empty());
        let ast = parsed.ast(source);
        let [declaration] = ast.attributes.as_slice() else {
            panic!("expected one attribute declaration");
        };
        assert!(declaration.public);
        assert_eq!(declaration.type_parameters[0].text, "T");
        assert_eq!(
            declaration
                .return_type
                .as_ref()
                .unwrap()
                .named()
                .unwrap()
                .0
                .text,
            "T"
        );
        assert!(matches!(
            declaration.body.as_ref().unwrap().tail,
            Some(Expr::Name(_))
        ));
    }
}
