//! Resolve declarative attributes in the module where they are written.

use super::super::constant::ConstValue;
use super::*;
use crate::ast::{Annotation, AnnotationContent, AttributeDeclaration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttributeTarget {
    Module,
    Function,
    Method,
    Struct,
    Enum,
    Trait,
    Operation,
    Implementation,
    TypeAlias,
    Attribute,
    Constant,
    Field,
    Parameter,
    Variant,
    Statement,
    MatchArm,
    Lambda,
}

impl AttributeTarget {
    pub(crate) fn from_syntax(node: tree_sitter::Node<'_>) -> Option<Self> {
        Some(match node.kind() {
            "function_declaration" if node.parent()?.kind() == "source_file" => Self::Function,
            "function_declaration"
            | "operation_function"
            | "initializer_declaration"
            | "trait_method" => Self::Method,
            "struct_declaration" => Self::Struct,
            "enum_declaration" => Self::Enum,
            "trait_declaration" => Self::Trait,
            "operation_declaration" => Self::Operation,
            "inherent_impl" | "trait_impl" | "operation_impl" | "collection_impl" => {
                Self::Implementation
            }
            "type_declaration" => Self::TypeAlias,
            "attribute_declaration" => Self::Attribute,
            "const_declaration" if node.parent()?.kind() == "source_file" => Self::Constant,
            "struct_field" | "enum_field" => Self::Field,
            "enum_variant" => Self::Variant,
            "parameter" | "lambda_parameter" => Self::Parameter,
            "block" => Self::Statement,
            "match_arm" => Self::MatchArm,
            "lambda_expression" => Self::Lambda,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Module => "Module",
            Self::Function => "Function",
            Self::Method => "Method",
            Self::Struct => "Struct",
            Self::Enum => "Enum",
            Self::Trait => "Trait",
            Self::Operation => "Operation",
            Self::Implementation => "Implementation",
            Self::TypeAlias => "TypeAlias",
            Self::Attribute => "Attribute",
            Self::Constant => "Constant",
            Self::Field => "Field",
            Self::Variant => "Variant",
            Self::Parameter => "Parameter",
            Self::Statement => "Statement",
            Self::MatchArm => "MatchArm",
            Self::Lambda => "Lambda",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AttributeCompletion {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) arguments: String,
    pub(crate) trusted_only: bool,
    pub(crate) documentation: bool,
    targets: Option<Vec<Name>>,
}

impl AttributeCompletion {
    pub(crate) fn allows(&self, target: AttributeTarget) -> bool {
        self.targets
            .as_ref()
            .is_none_or(|targets| targets.contains(&Name::new(target.name())))
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct DeclarationInfo {
    key: ItemKey,
    callable: FunctionInfo,
    completion: AttributeCompletion,
}

type Catalog = std::collections::BTreeMap<usize, VisibleAttributes>;
pub(super) type VisibleAttributes = HashMap<Name, Vec<Arc<DeclarationInfo>>>;

pub(super) fn check(files: &[Input<'_>], package: &mut PackageScope, models: &mut [SemanticModel]) {
    let catalog = declarations(files, package, models);
    package.attributes = (0..files.len())
        .map(|file| visible_names(files, &package.modules, &catalog, file))
        .collect();
    for (file, (ast, _)) in files.iter().enumerate() {
        let model = &mut models[file];
        model.visible_attributes = package.attributes[file]
            .iter()
            .flat_map(|(path, declarations)| {
                declarations.iter().map(|declaration| AttributeCompletion {
                    name: path.to_string(),
                    ..declaration.completion.clone()
                })
            })
            .collect();
        model.visible_attributes.sort_by(|left, right| {
            (&left.name, &left.signature).cmp(&(&right.name, &right.signature))
        });
        let resolver = package.scope(file, None);
        let mut check = |annotations: &[Annotation], target| {
            check_uses(model, &resolver, file, annotations, target);
        };
        for annotation in &ast.inner_annotations {
            if !annotation
                .annotation
                .name
                .text
                .as_str()
                .starts_with("scope::")
            {
                check(
                    std::slice::from_ref(&annotation.annotation),
                    AttributeTarget::Module,
                );
            }
        }
        for item in &ast.attributes {
            check(&item.annotations, AttributeTarget::Attribute);
            for parameter in &item.parameters {
                check(&parameter.annotations, AttributeTarget::Parameter);
            }
        }
        for item in &ast.structs {
            check(&item.annotations, AttributeTarget::Struct);
            for field in &item.fields {
                check(&field.annotations, AttributeTarget::Field);
            }
        }
        for item in &ast.enums {
            check(&item.annotations, AttributeTarget::Enum);
            for variant in &item.variants {
                check(&variant.annotations, AttributeTarget::Variant);
                if let ast::EnumPayload::Named(fields) = &variant.payload {
                    for field in fields {
                        check(&field.annotations, AttributeTarget::Field);
                    }
                }
            }
        }
        for item in &ast.traits {
            check(&item.annotations, AttributeTarget::Trait);
        }
        for item in &ast.types {
            check(&item.annotations, AttributeTarget::TypeAlias);
        }
        for item in &ast.operations {
            check(&item.annotations, AttributeTarget::Operation);
        }
        for item in &ast.constants {
            check(&item.annotations, AttributeTarget::Constant);
        }
        for annotations in ast
            .inherent_impls
            .iter()
            .map(|item| &item.annotations)
            .chain(ast.trait_impls.iter().map(|item| &item.annotations))
            .chain(ast.operation_impls.iter().map(|item| &item.annotations))
            .chain(ast.collection_impls.iter().map(|item| &item.annotations))
        {
            check(annotations, AttributeTarget::Implementation);
        }
        let functions = ast
            .functions
            .iter()
            .map(|function| (function, AttributeTarget::Function));
        let methods = ast
            .structs
            .iter()
            .flat_map(|item| &item.initializers)
            .chain(ast.traits.iter().flat_map(|item| &item.methods))
            .chain(ast.trait_impls.iter().flat_map(|item| &item.functions))
            .chain(ast.inherent_impls.iter().flat_map(|item| &item.functions))
            .chain(ast.operation_impls.iter().flat_map(|item| &item.functions))
            .chain(ast.collection_impls.iter().map(|item| &item.constructor))
            .map(|method| (method, AttributeTarget::Method));
        for (function, target) in functions.chain(methods) {
            check(&function.annotations, target);
            for parameter in &function.parameters {
                check(&parameter.annotations, AttributeTarget::Parameter);
            }
        }
    }
}

pub(crate) fn check_uses(
    model: &mut SemanticModel,
    resolver: &dyn Resolver,
    file: usize,
    annotations: &[Annotation],
    target: AttributeTarget,
) {
    for annotation in annotations {
        let path = normalize(annotation.name.text.as_str());
        if contracts::is_contract(&path)
            || (target == AttributeTarget::Trait && path == records::DEFAULT_STORAGE_ATTRIBUTE)
        {
            continue;
        }
        let overloads = resolver.attribute_family(Name::new(&path));
        if overloads.is_empty() {
            let mut message = format!("unknown attribute `{path}`");
            if let Some(suggestion) =
                closest_name(&path, resolver.attribute_names().iter().map(Name::as_str))
            {
                message.push_str(&format!(". Did you mean `{suggestion}`?"));
            }
            model.report(
                "nv::semantic::unknown_name",
                message,
                annotation.name.span.clone(),
            );
            continue;
        }
        if overloads
            .iter()
            .all(|overload| overload.completion.trusted_only)
            && !resolver.allows_compiler_attributes(if overloads[0].key.name == "lang" {
                ProjectPermission::LangItems
            } else {
                ProjectPermission::Intrinsics
            })
        {
            let span = &annotation.name.span;
            if !model.diagnostics.iter().any(|diagnostic| {
                diagnostic.span == *span && diagnostic.code == "nv::semantic::annotation"
            }) {
                model.report(
                    "nv::semantic::annotation",
                    "this package lacks the trusted permission required by the compiler attribute"
                        .into(),
                    span.clone(),
                );
            }
            continue;
        }
        model.check_attribute(annotation, target, overloads, resolver, file);
    }
}

fn declarations(
    files: &[Input<'_>],
    package: &PackageScope,
    models: &mut [SemanticModel],
) -> Catalog {
    files
        .iter()
        .enumerate()
        .filter(|(_, (ast, _))| !ast.attributes.is_empty())
        .map(|(file, (ast, source))| {
            let model = &mut models[file];
            let mut catalog = VisibleAttributes::new();
            for item in &ast.attributes {
                let family = catalog.entry(item.name.text).or_default();
                let key = ItemKey::new(file, ItemKind::Attribute, item.name.text, family.len());
                family.push(Arc::new(declare(item, key, *source, package, model)));
            }
            (file, catalog)
        })
        .collect()
}

fn declare(
    item: &AttributeDeclaration,
    key: ItemKey,
    source: SourceText<'_>,
    package: &PackageScope,
    model: &mut SemanticModel,
) -> DeclarationInfo {
    let signature = format!(
        "{}attribute {}",
        if item.public { "pub " } else { "" },
        source
            .get(item.name.span.start..item.header_end)
            .unwrap_or(item.name.text.as_str())
            .trim_end()
    );
    let function = Function {
        header_start: item.name.span.start,
        annotations: Vec::new(),
        span: item.name.span.start..item.header_end,
        public: item.public,
        name: Some(item.name.clone()),
        type_parameters: item.type_parameters.clone(),
        parameters: item.parameters.clone(),
        return_type: item.return_type.clone(),
        error_type: None,
        effects: None,
        constraints: Vec::new(),
        body: None,
    };
    let index = model.declarations.len();
    let callable = build_function(
        FunctionKey {
            attribute: true,
            file: key.file,
            name: key.name,
            overload: key.ordinal,
        },
        &function,
        FunctionSource {
            text: source,
            bundled: false,
        },
        model,
        &package.types[key.file.index()],
        None,
        &package.lang_items,
    );
    let declaration = &mut model.declarations[index];
    declaration.signature = signature.clone().into();
    declaration.id = DefKey::Item(key);
    declaration.kind = SymbolKind::Attribute;
    if let Some(docs) = model.annotation_documentation(&item.annotations) {
        model.documentation.insert(DefKey::Item(key), docs);
    }
    let targets = declared_targets(item, model);
    let arguments = callable
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            let value = format!("${}", index + 1);
            parameter
                .label
                .map_or_else(|| value.clone(), |label| format!("{label}: {value}"))
        })
        .collect::<Vec<_>>()
        .join(", ");
    DeclarationInfo {
        key,
        callable,
        completion: AttributeCompletion {
            name: String::new(),
            signature,
            arguments,
            targets,
            trusted_only: package.modules.names[key.file.index()].as_deref()
                == Some("nv::lang::compiler"),
            documentation: model
                .doc_attribute
                .as_ref()
                .is_some_and(|doc| doc.key == key),
        },
    }
}

fn declared_targets(item: &AttributeDeclaration, model: &mut SemanticModel) -> Option<Vec<Name>> {
    let annotation = item.annotations.iter().find(|annotation| {
        matches!(
            annotation.name.text.as_str(),
            "meta::targets" | "nv::meta::targets" | "nv::lang::meta::targets"
        )
    })?;
    let targets = (|| {
        let AnnotationContent::Arguments(arguments) = &annotation.content else {
            return None;
        };
        let [
            Argument {
                label: None,
                value:
                    Some(Expr::Collection {
                        target: None,
                        entries: false,
                        items,
                        ..
                    }),
                ..
            },
        ] = arguments.as_slice()
        else {
            return None;
        };
        items
            .iter()
            .map(|item| {
                if let Expr::VariantShorthand {
                    name,
                    type_arguments: None,
                    arguments: None,
                    ..
                } = &item.value
                {
                    Some(name.text)
                } else {
                    None
                }
            })
            .collect::<Option<Vec<_>>>()
    })();
    if targets.is_none() {
        model.report(
            "nv::semantic::annotation_target",
            "expected a list of attribute targets".into(),
            annotation.name.span.clone(),
        );
    }
    Some(targets.unwrap_or_default())
}

fn visible_names(
    files: &[Input<'_>],
    modules: &Modules,
    catalog: &Catalog,
    file: usize,
) -> VisibleAttributes {
    let mut names = VisibleAttributes::new();
    for (&owner, entries) in catalog {
        if !modules.can_access(file, owner) {
            continue;
        }
        let mut prefixes = Vec::new();
        if let Some(path) = &modules.names[owner] {
            prefixes.push(path.clone());
            if let Some(short) = path.strip_prefix("nv::lang::") {
                prefixes.push(format!("nv::{short}"));
                if modules
                    .resolve(file, short)
                    .is_none_or(|target| target == owner)
                {
                    prefixes.push(short.to_owned());
                }
            }
            if let Some((_, local)) = path.split_once("::")
                && modules.resolve(file, local) == Some(owner)
            {
                prefixes.push(local.to_owned());
            }
        }
        prefixes.extend(
            modules.aliases[file]
                .iter()
                .filter(|(_, index)| **index == owner)
                .map(|(alias, _)| alias.clone()),
        );
        for (member, definitions) in entries {
            let public: Vec<_> = definitions
                .iter()
                .filter(|def| def.callable.public || owner == file)
                .cloned()
                .collect();
            if public.is_empty() {
                continue;
            }
            if owner == file {
                names.insert(*member, public.clone());
            }
            for prefix in &prefixes {
                names.insert(Name::new(&format!("{prefix}::{member}")), public.clone());
            }
        }
    }
    for import in &files[file].0.imports {
        if import.types {
            continue;
        }
        let Some(owner) = modules.resolve(file, &path_name(&import.path)) else {
            continue;
        };
        for member in &import.members {
            if let Some(definitions) = catalog
                .get(&owner)
                .and_then(|entries| entries.get(&member.text))
            {
                names.entry(member.text).or_insert_with(|| {
                    definitions
                        .iter()
                        .filter(|def| def.callable.public || owner == file)
                        .cloned()
                        .collect()
                });
            }
        }
    }
    names.retain(|_, definitions| !definitions.is_empty());
    names
}

impl SemanticModel {
    fn check_attribute(
        &mut self,
        annotation: &Annotation,
        target: AttributeTarget,
        overloads: &[Arc<DeclarationInfo>],
        resolver: &dyn Resolver,
        file: usize,
    ) {
        let span = &annotation.name.span;
        let name = annotation.name.text;
        let arguments = match &annotation.content {
            AnnotationContent::Arguments(arguments) => Cow::Borrowed(arguments.as_slice()),
            AnnotationContent::String(value) | AnnotationContent::Markdown(value) => {
                let expression = if matches!(annotation.content, AnnotationContent::String(_)) {
                    Expr::String(value.clone())
                } else {
                    Expr::Markdown(value.clone())
                };
                Cow::Owned(vec![Argument {
                    span: value.span.clone(),
                    label: None,
                    value: Some(expression),
                }])
            }
        };
        let constant = |name| resolver.public_constant_reference(name);
        let values: Result<Vec<_>, _> = arguments
            .iter()
            .filter_map(|argument| argument.value.as_ref())
            .map(|expression| ConstValue::read(expression, &constant))
            .collect();
        let values = match values {
            Ok(values) => values,
            Err(invalid) => {
                match invalid {
                    Expr::String(value) | Expr::Markdown(value) => {
                        self.string(value);
                    }
                    Expr::Integer(value) => {
                        self.default_number(value, false);
                    }
                    _ => self.report(
                        "nv::annotation::non_constant_argument",
                        "attribute arguments must be compile-time constants".into(),
                        expression_span(invalid),
                    ),
                }
                return;
            }
        };
        let dummy = empty_function(file);
        let body = Body {
            function: &dummy,
            parameters: 0,
            initializer_body: false,
            pure: true,
            unreachable: false,
            loop_frame: None,
            lambda: None,
            defer_depth: 0,
        };
        let scope = Scope {
            resolver,
            pipe: None,
            refinements: &[],
        };
        let candidates: Vec<_> = overloads
            .iter()
            .filter(|def| def.completion.allows(target))
            .collect();
        if candidates.is_empty() {
            self.report(
                "nv::semantic::annotation_target",
                format!("attribute `{name}` cannot be used on {}", target.name()),
                span.clone(),
            );
            return;
        }
        let mut probe = empty_model(&self.core);
        let (contextual, argument_types) = probe.prepare_arguments(&arguments, body, scope);
        let call = CallSite {
            callee: &annotation.name,
            span,
            arguments: &arguments,
            argument_types: &argument_types,
            contextual,
            explicit_types: None,
        };
        let mut matches = Vec::new();
        let mut errors = Vec::new();
        for definition in &candidates {
            let callable = &definition.callable;
            let Some(slots) = argument_slots(&arguments, callable) else {
                continue;
            };
            let (types, diagnostics) = if contextual {
                match probe.probe_contextual_arguments(call, body, scope, callable, &slots) {
                    Ok(result) => result,
                    Err(error) => {
                        errors.extend(error.diagnostic(callable, span, &arguments));
                        continue;
                    }
                }
            } else {
                (argument_types.clone(), probe.diagnostics.clone())
            };
            if !diagnostics.is_empty() {
                errors.extend(diagnostics);
                continue;
            }
            let coerce =
                |actual: &Type, expected: &_| scope.coercion(actual, expected, body.function);
            match super::super::inference::match_call(
                callable, None, &types, &slots, &arguments, &coerce,
            ) {
                Ok(substitutions) => matches.push((definition, slots, substitutions)),
                Err(error) => errors.extend(error.diagnostic(callable, span, &arguments)),
            }
        }
        match matches.as_slice() {
            [(definition, slots, substitutions)] => {
                let types = self.contextual_arguments(
                    &arguments,
                    body,
                    scope,
                    &definition.callable,
                    slots,
                    substitutions,
                );
                self.checked_attributes.push((
                    definition.key,
                    span.clone(),
                    values.into_iter().zip(types).collect(),
                ));
                self.bind_argument_labels(&arguments, &definition.callable, slots);
                self.references.push(Reference {
                    span: span.clone(),
                    target: DefKey::Item(definition.key),
                    kind: SymbolKind::Attribute,
                });
            }
            [] if let Some(doc) = &self.doc_attribute
                && candidates
                    .iter()
                    .all(|definition| definition.completion.documentation) =>
            {
                self.report(
                    "nv::semantic::annotation",
                    doc.signature.argument_error(),
                    span.clone(),
                );
            }
            [] if candidates.len() == 1 && !errors.is_empty() => self.diagnostics.extend(errors),
            [] => self.report(
                "nv::semantic::annotation_argument",
                format!("no signature of attribute `{name}` matches these arguments"),
                span.clone(),
            ),
            _ => self.report(
                "nv::semantic::ambiguous_call",
                format!("more than one signature of attribute `{name}` matches these arguments"),
                span.clone(),
            ),
        }
    }
}

fn closest_name<'a>(path: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    names
        .filter(|name| {
            let (prefix, member) = name.rsplit_once("::").unwrap_or(("", name));
            let (requested_prefix, requested_member) = path.rsplit_once("::").unwrap_or(("", path));
            prefix == requested_prefix
                && member != requested_member
                && one_edit(member, requested_member)
        })
        .min()
}

fn one_edit(left: &str, right: &str) -> bool {
    let shared = left
        .bytes()
        .zip(right.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    let left = &left.as_bytes()[shared..];
    let right = &right.as_bytes()[shared..];
    match (left, right) {
        ([a, b, rest @ ..], [c, d, tail @ ..]) if a == d && b == c => rest == tail,
        ([_first, rest @ ..], [_second, tail @ ..]) if left.len() == right.len() => rest == tail,
        ([_first, rest @ ..], _) if left.len() > right.len() => rest == right,
        (_, [_first, rest @ ..]) => left == rest,
        _ => false,
    }
}
