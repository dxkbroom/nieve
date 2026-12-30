//! Resolve declarative attributes in the module where they are written.

use super::super::constant::ConstValue;
use super::*;
use crate::Code;
use crate::ast::{Annotation, AnnotationContent, AttributeDeclaration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttributeTarget {
    Package,
    Module,
    Function,
    FunctionType,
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
    Diagnostic,
    Requirement,
}

impl AttributeTarget {
    pub(crate) fn from_syntax(node: tree_sitter::Node<'_>) -> Option<Self> {
        Some(match node.kind() {
            "type_name" => Self::FunctionType,
            "function_declaration" if node.parent()?.kind() == "source_file" => Self::Function,
            "function_declaration" | "initializer_declaration" | "trait_method" => Self::Method,
            "struct_declaration" => Self::Struct,
            "enum_declaration" => Self::Enum,
            "trait_declaration" => Self::Trait,
            "operation_declaration" => Self::Operation,
            "inherent_impl" | "impl_declaration" => Self::Implementation,
            "type_declaration" => Self::TypeAlias,
            "attribute_declaration" => Self::Attribute,
            "diagnostic_declaration" => Self::Diagnostic,
            "requirement_declaration" => Self::Requirement,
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

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Package => "Package",
            Self::Module => "Module",
            Self::Function => "Function",
            Self::FunctionType => "FunctionType",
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
            Self::Diagnostic => "Diagnostic",
            Self::Requirement => "Requirement",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AttributeParameterCompletion {
    pub(crate) label: Option<Name>,
    pub(crate) ty: Option<Type>,
    pub(crate) has_default: bool,
    pub(crate) within: Option<usize>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct AttributeCompletion {
    /// The declaration this entry names. One declaration is visible under several paths.
    pub(crate) key: ItemKey,
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) arguments: String,
    pub(crate) parameters: Vec<AttributeParameterCompletion>,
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
    pub(super) key: ItemKey,
    pub(super) callable: FunctionInfo,
    pub(super) role: Option<super::super::lang::Role>,
    has_body: bool,
    completion: AttributeCompletion,
}

impl DeclarationInfo {
    fn value_type(&self) -> Option<&Type> {
        if self.has_body {
            self.callable.return_type.as_ref()
        } else {
            None
        }
    }
}

type Catalog = std::collections::BTreeMap<usize, VisibleAttributes>;
pub(super) type VisibleAttributes = HashMap<Name, Vec<Arc<DeclarationInfo>>>;

pub(super) fn index(
    files: &[Input<'_>],
    package: &mut PackageScope,
    models: &mut [SemanticModel],
    imports: &[super::super::imports::ImportedAttributes],
) {
    let catalog = declarations(files, package, models);
    package.attributes = (0..files.len())
        .map(|file| visible_names(&package.modules, &catalog, file, &imports[file]))
        .collect();
    for (model, visible) in models.iter_mut().zip(&package.attributes) {
        model.visible_attributes = visible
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
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Attachment {
    target: AttributeTarget,
    annotations: Vec<Annotation>,
    context: Option<BodyKey>,
}

#[derive(Default, PartialEq, Eq)]
pub(crate) struct AttributeIndex {
    pub(crate) order: Vec<DefKey>,
    pub(crate) sites: HashMap<DefKey, Vec<Attachment>>,
}

impl AttributeIndex {
    fn insert(
        &mut self,
        owner: DefKey,
        annotations: &[Annotation],
        target: AttributeTarget,
        context: Option<BodyKey>,
    ) {
        if annotations.is_empty() {
            return;
        }
        self.sites
            .entry(owner)
            .or_insert_with(|| {
                self.order.push(owner);
                Vec::new()
            })
            .push(Attachment {
                target,
                annotations: annotations.to_vec(),
                context,
            });
    }
}

pub(super) fn index_attachments(
    ast: &SourceFile,
    package: &PackageScope,
    file: usize,
    base: &SemanticModel,
) -> AttributeIndex {
    let mut result = AttributeIndex::default();
    let positions = std::cell::OnceCell::<HashMap<usize, DefKey>>::new();
    let file_body = BodyKey::File(FileId::new(file));
    let owner_at = |annotations: &[Annotation], name: Option<&Text>| -> Option<DefKey> {
        if annotations.is_empty() {
            return None;
        }
        let name = name?;
        let positions = positions.get_or_init(|| {
            base.declarations
                .iter()
                .map(|decl| (decl.span.start, decl.id))
                .collect()
        });
        positions.get(&name.span.start).copied()
    };
    let mut check = |annotations: &[Annotation], target, owner: Option<DefKey>| {
        let Some(first) = annotations.first() else {
            return;
        };
        let owner = owner.unwrap_or_else(|| site_key(file_body, first));
        result.insert(owner, annotations, target, None);
    };
    for annotation in &ast.inner_annotations {
        if !package.modules.selections[file]
            .consumed
            .contains(&annotation.annotation.name.span.start)
        {
            check(
                std::slice::from_ref(&annotation.annotation),
                AttributeTarget::Module,
                Some(DefKey::Module(FileId::new(file))),
            );
        }
    }
    for item in &ast.structs {
        check(
            &item.annotations,
            AttributeTarget::Struct,
            owner_at(&item.annotations, item.name.as_ref()),
        );
        for field in &item.fields {
            check(
                &field.annotations,
                AttributeTarget::Field,
                owner_at(&field.annotations, field.name.as_ref()),
            );
        }
    }
    for item in &ast.enums {
        check(
            &item.annotations,
            AttributeTarget::Enum,
            owner_at(&item.annotations, item.name.as_ref()),
        );
        for variant in &item.variants {
            check(
                &variant.annotations,
                AttributeTarget::Variant,
                owner_at(&variant.annotations, variant.name.as_ref()),
            );
            if let ast::EnumPayload::Named(fields) = &variant.payload {
                for field in fields {
                    check(
                        &field.annotations,
                        AttributeTarget::Field,
                        owner_at(&field.annotations, field.name.as_ref()),
                    );
                }
            }
        }
    }
    for item in &ast.traits {
        check(
            &item.annotations,
            AttributeTarget::Trait,
            owner_at(&item.annotations, Some(&item.name)),
        );
    }
    for item in &ast.types {
        check(
            &item.annotations,
            AttributeTarget::TypeAlias,
            owner_at(&item.annotations, Some(&item.name)),
        );
    }
    for item in &ast.operations {
        check(
            &item.annotations,
            AttributeTarget::Operation,
            owner_at(&item.annotations, Some(&item.name)),
        );
    }
    for item in &ast.constants {
        check(
            &item.annotations,
            AttributeTarget::Constant,
            owner_at(&item.annotations, item.name.as_ref()),
        );
    }
    for item in &ast.diagnostics {
        check(
            &item.annotations,
            AttributeTarget::Diagnostic,
            owner_at(&item.annotations, Some(&item.name)),
        );
    }
    for item in &ast.requirements {
        check(
            &item.annotations,
            AttributeTarget::Requirement,
            owner_at(&item.annotations, Some(&item.name)),
        );
    }
    for annotations in ast
        .inherent_impls
        .iter()
        .map(|item| &item.annotations)
        .chain(ast.impls.iter().map(|item| &item.annotations))
    {
        check(annotations, AttributeTarget::Implementation, None);
    }
    let mut ordinals = HashMap::new();
    for item in &ast.attributes {
        let index = ordinals.entry(item.name.text).or_insert(0);
        let key = ItemKey::attribute(file, item.name.text, *index);
        *index += 1;
        let context = Some(BodyKey::Item(key));
        result.insert(
            DefKey::Item(key),
            &item.annotations,
            AttributeTarget::Attribute,
            context,
        );
        let owner = FunctionKey {
            attribute: true,
            file: key.file,
            name: key.name,
            overload: key.ordinal,
        };
        for (index, parameter) in item.parameters.iter().enumerate() {
            result.insert(
                DefKey::Parameter { owner, index },
                &parameter.annotations,
                AttributeTarget::Parameter,
                context,
            );
        }
    }
    for &index in &package.annotated_functions[file] {
        let (_, function, _) = &package.declarations[index];
        let target = if matches!(package.paths[index], NodePath::Function(_)) {
            AttributeTarget::Function
        } else {
            AttributeTarget::Method
        };
        let info = &package.functions[index];
        let context = Some(info.body);
        result.insert(info.definition, &function.annotations, target, context);
        if let Some(owner) = info.key() {
            for (index, parameter) in function.parameters.iter().enumerate() {
                result.insert(
                    DefKey::Parameter { owner, index },
                    &parameter.annotations,
                    AttributeTarget::Parameter,
                    context,
                );
            }
        }
    }
    result
}

pub(super) fn check_attached(
    package: &PackageScope,
    file: usize,
    base: &SemanticModel,
    owner: DefKey,
    sites: &[Attachment],
    filter: Option<&Type>,
    evaluator: &crate::eval::Evaluate<'_>,
) -> SemanticModel {
    let mut model = empty_model(&base.core);
    model.doc_attribute.clone_from(&base.doc_attribute);
    model.diagnostics.extend(
        base.diagnostics
            .iter()
            .filter(|diagnostic| {
                diagnostic.code == Code::Annotation
                    && sites.iter().any(|site| {
                        site.annotations
                            .iter()
                            .any(|annotation| annotation.name.span == diagnostic.span)
                    })
            })
            .cloned(),
    );
    let existing = model.diagnostics.len();
    for site in sites {
        let resolver = match site.context {
            Some(BodyKey::Item(key)) if key.kind == ItemKind::Attribute => {
                package.attribute_scope(key, Some(evaluator))
            }
            context => Some(PackageResolver {
                evaluator: Some(evaluator),
                ..package.scope(file, context.and_then(|key| package.callable_position(key)))
            }),
        };
        if let Some(resolver) = resolver {
            check_uses(
                &mut model,
                &resolver,
                file,
                &site.annotations,
                Application {
                    target: site.target,
                    owner,
                    filter,
                },
            );
        }
    }
    model.diagnostics.drain(..existing);
    model
}

fn site_key(body: BodyKey, first: &Annotation) -> DefKey {
    DefKey::AttributeSite {
        owner: body,
        offset: first.name.span.start,
    }
}

pub(crate) fn check_site_uses(
    model: &mut SemanticModel,
    resolver: &dyn Resolver,
    file: usize,
    annotations: &[Annotation],
    target: AttributeTarget,
    body: BodyKey,
) {
    if let Some(first) = annotations.first() {
        check_uses(
            model,
            resolver,
            file,
            annotations,
            Application {
                target,
                owner: site_key(body, first),
                filter: None,
            },
        );
    }
}

#[derive(Clone, Copy)]
struct Application<'a> {
    target: AttributeTarget,
    owner: DefKey,
    filter: Option<&'a Type>,
}

fn accepts_reflected_type(filter: Option<&Type>, actual: Option<&Type>) -> bool {
    filter.is_none_or(|filter| *filter == Type::Builtin(Primitive::Any) || Some(filter) == actual)
}

fn check_uses(
    model: &mut SemanticModel,
    resolver: &dyn Resolver,
    file: usize,
    annotations: &[Annotation],
    application: Application<'_>,
) {
    for annotation in annotations {
        let path = normalize(annotation.name.text.as_str());
        let overloads = resolver.attribute_family(Name::new(&path));
        if application.filter.is_some()
            && !overloads.iter().any(|definition| {
                accepts_reflected_type(application.filter, definition.value_type())
                    || (definition.has_body && !definition.callable.type_parameters.is_empty())
            })
        {
            continue;
        }
        if overloads.is_empty() {
            let mut message = format!("unknown attribute `{path}`");
            if let Some(suggestion) =
                closest_name(&path, resolver.attribute_names().iter().map(Name::as_str))
            {
                message.push_str(&format!(". Did you mean `{suggestion}`?"));
            }
            model.report(Code::UnknownName, message, annotation.name.span.clone());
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
            if !model
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.span == *span && diagnostic.code == Code::Annotation)
            {
                model.report(
                    Code::Annotation,
                    "this package lacks the trusted permission required by the compiler attribute"
                        .into(),
                    span.clone(),
                );
            }
            continue;
        }
        model.check_attribute(annotation, overloads, resolver, file, application);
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
                let key = ItemKey::attribute(file, item.name.text, family.len());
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
        phase: ast::CallablePhase::Runtime,
        header_start: item.name.span.start,
        annotations: Vec::new(),
        span: item.name.span.start..item.header_end,
        public: item.public,
        name: Some(item.name.clone()),
        type_parameters: item.type_parameters.clone(),
        effect_parameters: Vec::new(),
        parameters: item.parameters.clone(),
        return_type: item.return_type.clone(),
        error_type: None,
        effects: None,
        requires: Vec::new(),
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
            intrinsics: false,
        },
        model,
        &package.types[key.file.index()],
        None,
        &package.lang_items,
        |_| None,
    );
    let declaration = &mut model.declarations[index];
    declaration.signature = signature.clone().into();
    declaration.id = DefKey::Item(key);
    declaration.kind = SymbolKind::Attribute;
    let targets = declared_targets(item, &package.modules, model);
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
    let within = within_parameters(item, &callable, &package.modules, model);
    let parameters = callable
        .parameters
        .iter()
        .zip(within)
        .map(|(parameter, within)| AttributeParameterCompletion {
            label: parameter.label,
            ty: parameter.ty.clone(),
            has_default: parameter.has_default,
            within,
        })
        .collect();
    DeclarationInfo {
        key,
        callable,
        role: package
            .modules
            .has_permission(key.file.index(), ProjectPermission::LangItems)
            .then(|| super::super::lang::role_of(&item.annotations))
            .flatten(),
        has_body: item.body.is_some(),
        completion: AttributeCompletion {
            key,
            name: String::new(),
            signature,
            arguments: model
                .doc_attribute
                .as_ref()
                .filter(|doc| doc.key == key)
                .map_or(arguments, |doc| doc.signature.snippet()),
            parameters,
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

fn within_parameters(
    item: &AttributeDeclaration,
    callable: &FunctionInfo,
    modules: &Modules,
    model: &mut SemanticModel,
) -> Vec<Option<usize>> {
    item.parameters
        .iter()
        .enumerate()
        .map(|(slot, parameter)| {
            let annotation = parameter.annotations.iter().find(|annotation| {
                modules.has_attribute_role(annotation, super::super::lang::Role::Within)
            })?;
            let AnnotationContent::Arguments(arguments) = &annotation.content else {
                return None;
            };
            let [
                Argument {
                    label: None,
                    value: Some(Expr::Name(binding)),
                    ..
                },
            ] = arguments.as_slice()
            else {
                return None;
            };
            let other = callable.bindings.get(&binding.text).copied().flatten();
            let valid = other.filter(|&other| {
                other < slot
                    && matches!(
                        callable.parameters[other].ty,
                        Some(Type::EntityRef(
                            super::super::lang::ReferenceKind::Module,
                            _
                        ))
                    )
                    && callable.parameters[slot]
                        .ty
                        .as_ref()
                        .is_some_and(entity::expects_reference)
            });
            if valid.is_none() && other.is_some() {
                model.report(
                    Code::AnnotationInvalidReference,
                    "within requires a reference parameter and an earlier ModuleRef parameter"
                        .into(),
                    annotation.name.span.clone(),
                );
            }
            valid
        })
        .collect()
}

/// The case names listed by a `#[meta::targets([.Case, ...])]` annotation.
///
/// Targets are read before attribute values are evaluated, because checking any attribute,
/// `meta::targets` included, needs them. The annotation is found by its declared role.
pub(crate) fn target_list(annotation: &Annotation) -> Option<Vec<Name>> {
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
        .collect()
}

fn declared_targets(
    item: &AttributeDeclaration,
    modules: &Modules,
    model: &mut SemanticModel,
) -> Option<Vec<Name>> {
    let annotation = item.annotations.iter().find(|annotation| {
        modules.has_attribute_role(annotation, super::super::lang::Role::AttributeTargets)
    })?;
    let targets = target_list(annotation);
    if targets.is_none() {
        model.report(
            Code::AnnotationTarget,
            "expected a list of attribute targets".into(),
            annotation.name.span.clone(),
        );
    }
    Some(targets.unwrap_or_default())
}

fn visible_names(
    modules: &Modules,
    catalog: &Catalog,
    file: usize,
    imports: &super::super::imports::ImportedAttributes,
) -> VisibleAttributes {
    let mut names = VisibleAttributes::new();
    for (&owner, entries) in catalog {
        if !modules.can_access(file, owner) {
            continue;
        }
        let mut prefixes = Vec::new();
        if let Some(module) = modules.core_module(owner) {
            // Bundled modules follow the one spelling rule shared with every bundled reader. A
            // short form is offered only where it still names this module.
            for prefix in
                super::super::module::bundled_prefixes(super::super::core::SOURCES[module].0)
            {
                if prefix.starts_with("nv::")
                    || modules
                        .resolve(file, &prefix)
                        .is_none_or(|target| target == owner)
                {
                    prefixes.push(prefix);
                }
            }
        } else if let Some(path) = &modules.names[owner] {
            prefixes.push(path.clone());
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
    for (&name, keys) in imports {
        names.entry(name).or_insert_with(|| {
            keys.iter()
                .filter_map(|key| {
                    catalog
                        .get(&key.file.index())?
                        .get(&key.name)?
                        .get(key.ordinal)
                        .cloned()
                })
                .collect()
        });
    }
    names.retain(|_, definitions| !definitions.is_empty());
    names
}

impl SemanticModel {
    fn check_attribute(
        &mut self,
        annotation: &Annotation,
        overloads: &[Arc<DeclarationInfo>],
        resolver: &dyn Resolver,
        file: usize,
        application: Application<'_>,
    ) {
        let Application {
            target,
            owner,
            filter,
        } = application;
        let span = &annotation.name.span;
        let name = annotation.name.text;
        let arguments = match &annotation.content {
            AnnotationContent::Arguments(arguments) => Cow::Borrowed(arguments.as_slice()),
            AnnotationContent::String(value) => Cow::Owned(vec![Argument {
                span: value.span.clone(),
                label: None,
                value: Some(Expr::String(value.clone())),
            }]),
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
                Code::AnnotationTarget,
                format!("attribute `{name}` cannot be used on {}", target.name()),
                span.clone(),
            );
            return;
        }
        let mut matches = Vec::new();
        let mut errors = Vec::new();
        for definition in &candidates {
            let callable = &definition.callable;
            let Some(slots) = argument_slots(&arguments, callable) else {
                continue;
            };
            let mut masked = Cow::Borrowed(arguments.as_ref());
            let mut entity_types = vec![None; arguments.len()];
            let mut modules = vec![None; callable.parameters.len()];
            let mut references = Vec::new();
            let mut probe = empty_model(&self.core);
            let values: Result<Vec<_>, _> = arguments
                .iter()
                .zip(&slots)
                .enumerate()
                .map(|(index, (argument, &slot))| {
                    let value = argument.value.as_ref().ok_or_else(|| {
                        Code::AnnotationArgument.diagnostic(
                            "an attribute argument needs a value",
                            argument.span.clone(),
                        )
                    })?;
                    if matches!(value, Expr::DefaultArgument(_)) {
                        return Ok(None);
                    }
                    if let Some(expected) = &callable.parameters[slot].ty
                        && entity::expects_reference(expected)
                    {
                        let within = definition.completion.parameters[slot]
                            .within
                            .map(|slot| {
                                modules[slot].ok_or_else(|| {
                                    Code::AnnotationInvalidReference.diagnostic(
                                        "this argument needs a module from an earlier argument",
                                        expression_span(value),
                                    )
                                })
                            })
                            .transpose()?;
                        let resolved = entity::read(
                            &probe,
                            resolver,
                            value,
                            expected,
                            within,
                            &mut references,
                        )?;
                        if let ConstValue::Module(module) = &resolved {
                            modules[slot] = Some(*module);
                        }
                        masked.to_mut()[index].value = None;
                        entity_types[index] = Some(expected.clone());
                        Ok(Some(resolved))
                    } else if let Some(expected) = &callable.parameters[slot].ty
                        && matches!(value, Expr::Call { .. })
                        && resolver.lang_type(LangItem::ContractTypeTest) == Some(expected)
                    {
                        let resolved =
                            read_type_test(&mut probe, resolver, value, &mut references)?;
                        masked.to_mut()[index].value = None;
                        entity_types[index] = Some(expected.clone());
                        Ok(Some(resolved))
                    } else {
                        read_constant(
                            &mut probe,
                            body,
                            scope,
                            callable.parameters[slot].ty.as_ref(),
                            value,
                        )
                        .map(Some)
                    }
                })
                .collect();
            let values = match values {
                Ok(values) => values,
                Err(error) => {
                    errors.push(error);
                    continue;
                }
            };
            let (contextual, mut argument_types) =
                probe.prepare_arguments(&masked, body, scope, false);
            let apply_entities = |types: &mut [Option<Type>]| {
                for (ty, entity) in types.iter_mut().zip(&entity_types) {
                    if let Some(entity) = entity {
                        *ty = Some(entity.clone());
                    }
                }
            };
            apply_entities(&mut argument_types);
            let call = CallSite {
                callee: &annotation.name,
                span,
                arguments: &masked,
                argument_types: &argument_types,
                contextual,
                explicit_types: None,
            };
            let (types, diagnostics) = if contextual {
                match probe.probe_contextual_arguments(call, body, scope, callable, &slots) {
                    Ok((mut types, diagnostics)) => {
                        apply_entities(&mut types);
                        (types, diagnostics)
                    }
                    Err(error) => {
                        errors.extend(error.diagnostic(callable, span, &arguments));
                        continue;
                    }
                }
            } else {
                (argument_types, probe.diagnostics)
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
                Ok(substitutions) => {
                    matches.push((definition, slots, substitutions, masked, values, references))
                }
                Err(error) => errors.extend(error.diagnostic(callable, span, &arguments)),
            }
        }
        match matches.as_slice() {
            [(definition, slots, substitutions, masked, values, references)] => {
                let value_type = definition
                    .value_type()
                    .and_then(|ty| ty.substitute(substitutions));
                if !accepts_reflected_type(filter, value_type.as_ref()) {
                    return;
                }
                self.contextual_arguments(
                    masked,
                    body,
                    scope,
                    &definition.callable,
                    slots,
                    substitutions,
                );
                self.references.extend(references.iter().cloned());
                let mut bound = vec![None; definition.callable.parameters.len()];
                for (&slot, value) in slots.iter().zip(values) {
                    bound[slot].clone_from(value);
                }
                let requires_evaluation = definition.has_body
                    || bound
                        .iter()
                        .any(|value| value.as_ref().is_none_or(ConstValue::contains_constant));
                let evaluated = if requires_evaluation {
                    resolver.evaluate_const(crate::eval::Expression {
                        span: span.clone(),
                        kind: crate::eval::Kind::Extension(crate::eval::CompilerKind::Attribute(
                            definition.key,
                            bound,
                        )),
                    })
                } else {
                    Ok(ConstValue::Record {
                        owner: definition.key,
                        fields: definition
                            .callable
                            .parameters
                            .iter()
                            .zip(bound)
                            .enumerate()
                            .filter_map(|(index, (parameter, value))| {
                                let binding =
                                    parameter.binding.as_ref().map(|binding| binding.text);
                                Some((super::evaluation::argument_field(index, binding), value?))
                            })
                            .collect(),
                    })
                };
                match evaluated {
                    Ok(value) => {
                        if super::super::test_discovery::test_marks_only(definition.key, &value)
                            && super::super::test_discovery::is_bundled_nv_test(
                                definition.key,
                                resolver
                                    .reference_module_name(definition.key.file)
                                    .as_ref()
                                    .map(|name| name.as_str()),
                            )
                        {
                            self.report(
                                Code::TestOnly,
                                "test is marked `only: true`; remove it before committing".into(),
                                span.clone(),
                            );
                        }
                        self.attribute_values.push((
                            owner,
                            super::super::model::AttributeValue {
                                attribute: definition.key,
                                span: span.clone(),
                                value,
                                value_type,
                                retention: Default::default(),
                            },
                        ));
                    }
                    Err(error) => self
                        .diagnostics
                        .push(super::evaluation::attribute_diagnostic(error)),
                }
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
                    Code::Annotation,
                    doc.signature.argument_error(),
                    span.clone(),
                );
            }
            [] if candidates.len() == 1 && !errors.is_empty() => self.diagnostics.extend(errors),
            [] => self.report(
                Code::AnnotationArgument,
                format!("no signature of attribute `{name}` matches these arguments"),
                span.clone(),
            ),
            _ => self.report(
                Code::AmbiguousCall,
                format!("more than one signature of attribute `{name}` matches these arguments"),
                span.clone(),
            ),
        }
    }
}

fn read_type_test(
    probe: &mut SemanticModel,
    resolver: &dyn Resolver,
    value: &Expr,
    references: &mut Vec<Reference>,
) -> Result<ConstValue, Diagnostic> {
    let invalid = |message: &'static str| {
        Code::ContractInvalidContract.diagnostic(message, expression_span(value))
    };
    let schema = resolver.contract_schema();
    let (name, ty) = if let Some(name) = schema.negation(value) {
        (name, None)
    } else if let Some((name, ty)) = schema.type_test(value) {
        (name, Some(ty))
    } else {
        return Err(invalid("expected a constant type test"));
    };
    // Predicate calls bypass normal call resolution because their argument names a parameter.
    if let Expr::Call {
        callee: Some(callee),
        ..
    } = value
        && let Expr::Name(callee) = callee.as_ref()
        && let Some(key) = schema.predicate_key(callee.text)
    {
        references.push(Reference {
            span: callee.span.clone(),
            target: DefKey::Function(key),
            kind: SymbolKind::Function,
        });
    }
    let parameter = resolver
        .parameter_reference(name.text)
        .ok_or_else(|| invalid("the tested value must name a parameter of this callable"))?;
    let result = if let Some(ty) = ty {
        let target = probe
            .resolve_type(ty, &[], None, resolver)
            .filter(Type::runtime_testable)
            .ok_or_else(|| invalid("a type test requires a concrete runtime type"))?;
        references.append(&mut probe.references);
        ConstValue::TypeTest { parameter, target }
    } else {
        ConstValue::Negated(parameter)
    };
    references.push(Reference {
        span: name.span.clone(),
        target: parameter,
        kind: SymbolKind::Parameter,
    });
    Ok(result)
}

fn read_constant(
    probe: &mut SemanticModel,
    body: Body<'_>,
    scope: Scope<'_>,
    expected: Option<&Type>,
    value: &Expr,
) -> Result<ConstValue, Diagnostic> {
    match ConstValue::read(value, &|name| {
        scope.resolver.public_constant_reference(name)
    }) {
        Ok(value) => Ok(value),
        Err(invalid) => {
            if let Expr::Integer(value) = invalid {
                probe.default_number(value, false, body, scope);
            }
            if let Some(error) = probe.diagnostics.pop() {
                return Err(error);
            }
            super::evaluation::constant_expression(value, expected, body, scope, &probe.core)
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
