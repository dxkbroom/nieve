use std::collections::HashMap;

use crate::{
    ast::{
        Argument, Expr, ForLoop, Function, ImplDeclaration, MapPositions, ParameterLabel,
        PatternKind, Text,
    },
    eval::{Expression, Intrinsic, Kind, Reflection, Value},
    semantic::{LangItem, module::Modules, records::VariantShapePayload, source_text::Input},
};
use nieve_syntax::ProjectPermission;

use super::{
    Body, BodyKey, ItemKey, Name, NodePath, PatternRequirement, PatternScope, Primitive, Scope,
    SemanticModel, Type, TypeScope, expression_span,
};

pub(super) struct Instance {
    pub(super) template_file: usize,
    template_impl: usize,
    pub(super) parameter: Name,
    pub(super) trait_type: crate::ast::TypeName,
    pub(super) methods: Vec<Function>,
}

impl Instance {
    pub(super) fn path(&self, implementation: usize, index: usize) -> NodePath {
        NodePath::Derived {
            implementation,
            template_file: self.template_file,
            template_impl: self.template_impl,
            index,
        }
    }
}

pub(super) fn marked(declaration: &ImplDeclaration, modules: &Modules) -> bool {
    declaration
        .annotations
        .iter()
        .any(|annotation| modules.has_attribute_role(annotation, "derive_template"))
}

fn trait_key(implementation: &ImplDeclaration, scope: &TypeScope) -> Option<ItemKey> {
    let (name, _) = implementation.subject.named()?;
    match scope.get(&super::normalize(name.text.as_str()))? {
        Type::Trait(shape) => Some(shape.key),
        _ => None,
    }
}

pub(super) fn instantiate(
    files: &[Input<'_>],
    types: &[TypeScope],
    modules: &Modules,
    models: &mut [SemanticModel],
) -> HashMap<(usize, usize), Instance> {
    let mut templates = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for (ordinal, declaration) in ast.impls.iter().enumerate() {
            if !marked(declaration, modules) {
                continue;
            }
            let shape = declaration.target.named();
            let parameter = match (declaration.type_parameters.as_slice(), shape) {
                ([parameter], Some((target, []))) if target.text == parameter.text => {
                    Some(parameter.text)
                }
                _ => None,
            };
            let problem = if !modules.has_permission(file, ProjectPermission::LangItems) {
                Some("only a trusted package can declare a derive template")
            } else if parameter.is_none() {
                Some("a derive template implements a trait for its single type parameter")
            } else if declaration.functions.is_empty()
                || declaration
                    .functions
                    .iter()
                    .any(|method| method.body.is_none())
            {
                Some("a derive template must supply method bodies")
            } else if trait_key(declaration, &types[file]).is_none() {
                Some("a derive template must name a declared trait")
            } else {
                None
            };
            if let Some(problem) = problem {
                models[file].report(
                    "nv::semantic::trait_impl",
                    problem.into(),
                    declaration.span.clone(),
                );
                continue;
            }
            let key = trait_key(declaration, &types[file]).expect("validated trait");
            match templates.entry(key) {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert((
                        file,
                        ordinal,
                        parameter.expect("validated parameter"),
                        declaration,
                    ));
                }
                std::collections::hash_map::Entry::Occupied(_) => models[file].report(
                    "nv::semantic::trait_impl",
                    "this trait already has a derive template".into(),
                    declaration.span.clone(),
                ),
            }
        }
    }
    let mut instances = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for (ordinal, declaration) in ast.impls.iter().enumerate() {
            if !declaration.type_parameters.is_empty()
                || !declaration.functions.is_empty()
                || !declaration.associated_types.is_empty()
                || !declaration.associated_effects.is_empty()
                || marked(declaration, modules)
            {
                continue;
            }
            let Some((template_file, template_impl, parameter, template)) =
                trait_key(declaration, &types[file]).and_then(|key| templates.get(&key).copied())
            else {
                continue;
            };
            let anchor = &declaration.target.span;
            let methods = template
                .functions
                .iter()
                .cloned()
                .map(|mut method| {
                    method.map_positions(&mut |_| anchor.start);
                    method.span = anchor.clone();
                    if let Some(name) = &mut method.name {
                        name.span = anchor.clone();
                    }
                    if let Some(receiver) = method.parameters.first_mut()
                        && receiver
                            .binding
                            .as_ref()
                            .is_some_and(|binding| binding.text == "self")
                        && let Some(ty) = &mut receiver.ty
                        && let crate::ast::TypeKind::Named {
                            name, arguments, ..
                        } = &mut ty.kind
                        && name.text == parameter
                        && arguments.is_empty()
                    {
                        name.text = Name::new("Self");
                    }
                    method.type_parameters.remove(0);
                    method.public = declaration.public;
                    method
                })
                .collect();
            let mut trait_type = template.subject.clone();
            trait_type.map_positions(&mut |_| anchor.start);
            instances.insert(
                (file, ordinal),
                Instance {
                    template_file,
                    template_impl,
                    parameter,
                    trait_type,
                    methods,
                },
            );
        }
    }
    instances
}

#[derive(Clone, Default)]
pub(in crate::semantic) struct State {
    bindings: Vec<ReflectedBinding>,
    pub(in crate::semantic) failures: Vec<(super::DefKey, crate::Diagnostic)>,
}

#[derive(Clone)]
struct ReflectedBinding {
    name: Name,
    owner: Type,
    value: Value,
}

fn record_field(value: &Value, field: Name) -> Option<&Value> {
    let Value::Record { fields, .. } = value else {
        return None;
    };
    fields
        .iter()
        .find_map(|(name, value)| (*name == field).then_some(value))
}

impl SemanticModel {
    fn reflected_binding(&self, name: Name) -> Option<&ReflectedBinding> {
        self.derive
            .as_ref()?
            .bindings
            .iter()
            .rev()
            .find(|binding| binding.name == name)
    }

    fn reflection_intrinsic(
        &self,
        name: &Text,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Intrinsic> {
        if self.has_local(name.text.as_str(), name.span.start)
            || body.function.bindings.contains_key(&name.text)
        {
            return None;
        }
        let family = if let Some((module, name)) = name.text.as_str().rsplit_once("::") {
            std::borrow::Cow::Owned(scope.resolver.qualified(module, name.trim())?)
        } else {
            scope.resolver.family(name.text)?
        };
        let [function] = family.as_ref() else {
            return None;
        };
        scope.resolver.function(*function).const_intrinsic
    }

    pub(super) fn resolve_reflected_loop(
        &mut self,
        loop_: &ForLoop,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> bool {
        let (Some(iterable), Some(pattern)) = (&loop_.iterable, &loop_.pattern) else {
            return false;
        };
        let (owner, role, values) = match iterable {
            Expr::Call {
                callee: Some(callee),
                type_arguments: Some(arguments),
                arguments: values,
                ..
            } if values.is_empty() => {
                let (Expr::Name(callee), [argument]) = (callee.as_ref(), arguments.as_slice())
                else {
                    return false;
                };
                let (request, role) = match self.reflection_intrinsic(callee, body, scope) {
                    Some(Intrinsic::ReflectFields) => {
                        (Reflection::Fields, LangItem::ReflectedField)
                    }
                    Some(Intrinsic::ReflectVariants) => {
                        (Reflection::Variants, LangItem::ReflectedVariant)
                    }
                    _ => return false,
                };
                let Some(owner) = self.resolve_type(
                    argument,
                    &body.function.type_parameters,
                    body.function.key(),
                    scope.resolver,
                ) else {
                    return true;
                };
                let values = match (request, &owner) {
                    (Reflection::Fields, Type::Enum(_))
                    | (Reflection::Variants, Type::Struct(_)) => Vec::new(),
                    _ => match scope.resolver.evaluate_const(Expression {
                        span: expression_span(iterable),
                        kind: Kind::Reflect {
                            request,
                            ty: owner.clone(),
                            item: None,
                            from: scope.resolver.source_file(),
                        },
                    }) {
                        Ok(Value::List(values)) => values,
                        _ => {
                            self.report(
                                "nv::semantic::trait_impl",
                                format!("cannot reflect the members of `{owner}` for this derive"),
                                expression_span(iterable),
                            );
                            return true;
                        }
                    },
                };
                (owner, role, values)
            }
            Expr::Field { base, name, .. }
                if let Expr::Name(base) = base.as_ref()
                    && let Some(binding) = self.reflected_binding(base.text)
                    && let Some(Value::List(values)) = record_field(&binding.value, name.text) =>
            {
                (
                    binding.owner.clone(),
                    LangItem::ReflectedField,
                    values.clone(),
                )
            }
            _ => return false,
        };
        let PatternKind::Bind(name) = &pattern.kind else {
            self.report(
                "nv::semantic::trait_impl",
                "a reflected loop needs a single binding".into(),
                pattern.span.clone(),
            );
            return true;
        };
        let Some(item) = scope.resolver.lang_type(role) else {
            self.missing_lang_item(role, pattern.span.clone());
            return true;
        };
        let frame = self.loop_frame(loop_.label.as_ref(), body);
        let body = Body {
            loop_frame: Some(&frame),
            ..body
        };
        let locals = self.locals.len();
        for value in values {
            let first_error = self.diagnostics.len();
            self.resolve_binding_pattern(
                pattern,
                Some(item),
                PatternScope {
                    body,
                    scope,
                    visible: loop_.body.span.start..loop_.body.scope_end,
                    bindings: &mut std::collections::HashSet::new(),
                },
                PatternRequirement::Iteration,
            );
            self.derive
                .as_mut()
                .expect("derived body")
                .bindings
                .push(ReflectedBinding {
                    name: name.text,
                    owner: owner.clone(),
                    value,
                });
            self.resolve_block(&loop_.body, body, scope, None);
            let binding = self
                .derive
                .as_mut()
                .expect("derived body")
                .bindings
                .pop()
                .expect("reflected loop binding");
            if let Some(Value::String(field)) = record_field(&binding.value, Name::new("name"))
                && role == LangItem::ReflectedField
            {
                let field_key = field_definition(&binding.value, field);
                for diagnostic in &mut self.diagnostics[first_error..] {
                    diagnostic.message =
                        format!("cannot derive for field `{field}`: {}", diagnostic.message);
                    if let Some(field_key) = field_key
                        && !diagnostic.is_warning()
                    {
                        diagnostic.code = "nv::semantic::derive_field";
                        self.derive
                            .as_mut()
                            .expect("derived body")
                            .failures
                            .push((field_key, diagnostic.clone()));
                    }
                }
            }
            self.locals.truncate(locals);
        }
        true
    }

    pub(super) fn reflected_projection(
        &mut self,
        name: &Text,
        arguments: &[Argument],
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Option<Type>> {
        let intrinsic = self.reflection_intrinsic(name, body, scope)?;
        if !matches!(
            intrinsic,
            Intrinsic::ReflectGet | Intrinsic::ReflectIsVariant
        ) {
            return None;
        }
        Some(self.project_reflected_member(name, intrinsic, arguments, body, scope))
    }

    fn project_reflected_member(
        &mut self,
        name: &Text,
        intrinsic: Intrinsic,
        arguments: &[Argument],
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if let [left, right] = arguments
            && left.label.is_none()
            && right.label.is_none()
            && let (Some(value), Some(Expr::Name(member))) = (&left.value, &right.value)
            && let Some(binding) = self.reflected_binding(member.text)
        {
            let owner = binding.owner.clone();
            let descriptor = binding.value.clone();
            let value = self.resolve_expression(value, body, scope)?;
            if value == owner {
                match (intrinsic, &descriptor) {
                    (Intrinsic::ReflectGet, descriptor) => {
                        if let Some(Value::FieldRef {
                            owner,
                            variant,
                            index,
                        }) = field_identity(descriptor)
                        {
                            return reflected_field_type(owner, *variant, *index, scope);
                        }
                    }
                    (Intrinsic::ReflectIsVariant, Value::Record { owner, .. })
                        if matches!(scope.resolver.lang_type(LangItem::ReflectedVariant),
                            Some(Type::Struct(shape)) if shape.key == *owner)
                            && matches!(value, Type::Enum(_)) =>
                    {
                        return Some(Type::Builtin(Primitive::Bool));
                    }
                    _ => {}
                }
            }
        }
        self.report(
            "nv::semantic::trait_impl",
            "a reflected projection needs a compile-time member of the receiver type".into(),
            name.span.clone(),
        );
        None
    }
}

fn field_definition(descriptor: &Value, name: &str) -> Option<super::DefKey> {
    let Value::FieldRef {
        owner,
        variant,
        index,
    } = field_identity(descriptor)?
    else {
        return None;
    };
    match owner {
        Type::Struct(shape) => Some(super::DefKey::Field {
            owner: shape.key,
            index: *index,
        }),
        Type::Enum(shape) => Some(super::DefKey::VariantField {
            owner: shape.key,
            variant: (*variant)?,
            name: Name::new(name),
        }),
        _ => None,
    }
}

fn field_identity(descriptor: &Value) -> Option<&Value> {
    let Value::Record { fields, .. } = descriptor else {
        return None;
    };
    fields
        .iter()
        .map(|(_, value)| value)
        .find(|value| matches!(value, Value::FieldRef { .. }))
}

fn reflected_field_type(
    owner: &Type,
    variant: Option<Name>,
    index: usize,
    scope: Scope<'_>,
) -> Option<Type> {
    match owner {
        Type::Struct(shape) if variant.is_none() => {
            let builder = scope.resolver.function(BodyKey::Item(shape.key));
            shape.member_type(builder.parameters.get(index)?.ty.as_ref())
        }
        Type::Enum(shape) => {
            let enumeration = scope.resolver.enum_shape(shape.key)?;
            let payload = enumeration
                .variants
                .iter()
                .find(|item| item.name == variant)?;
            let ty = match &payload.payload {
                VariantShapePayload::Positional(ty) if index == 0 => ty.as_ref(),
                VariantShapePayload::Named(fields) => fields.get(index)?.1.as_ref(),
                _ => None,
            };
            shape.member_type(ty)
        }
        _ => None,
    }
}

pub(super) fn memberwise_template<'a>(
    functions: &'a [super::FunctionInfo],
    declarations: &[(usize, &Function, Option<usize>)],
    reflected_field: Option<&Type>,
    models: &mut [SemanticModel],
) -> Option<&'a super::FunctionInfo> {
    let mut template = None;
    for (function, &(file, declaration, _)) in functions.iter().zip(declarations) {
        if function.role != Some(super::CallableRole::MemberwiseInitializer) {
            continue;
        }
        let valid = function.type_parameters.len() == 1
            && matches!(function.return_type, Some(Type::Parameter { index: 0, .. }))
            && matches!(function.parameters.as_slice(), [parameter]
                if matches!(&parameter.ty, Some(Type::Applied(Primitive::Vec, fields))
                    if fields.len() == 1 && fields.first() == reflected_field));
        if valid && template.is_none() {
            template = Some(function);
        } else {
            models[file].report(
                "nv::semantic::lang_item",
                "the memberwise initializer needs a unique template from reflected fields to its type parameter".into(),
                declaration.span.clone(),
            );
        }
    }
    template
}

pub(super) fn memberwise(
    template: Option<&super::FunctionInfo>,
    record: &super::Record,
    scope: &TypeScope,
    model: &mut SemanticModel,
    source: crate::semantic::source_text::SourceText<'_>,
) -> super::FunctionInfo {
    let (type_parameters, parameters) =
        super::records::register_fields(record, scope, model, source);
    let binder = std::sync::Arc::new(record.key.struct_binder());
    let arguments = type_parameters
        .iter()
        .enumerate()
        .map(|(index, name)| Type::Parameter {
            function: binder.clone(),
            index,
            name: *name,
        })
        .collect();
    let target = record.ty.with_nominal_arguments(arguments);
    let return_type = template
        .and_then(|template| template.return_type.as_ref())
        .and_then(|ty| ty.substitute(&[Some(target.clone())]))
        .or(Some(target));
    super::FunctionInfo {
        phase: crate::ast::CallablePhase::Runtime,
        comptime: false,
        prefers_specific_overload: false,
        public: record.declaration.public,
        type_parameters,
        effect_parameters: Vec::new(),
        parameters,
        bindings: HashMap::new(),
        return_type,
        owner: None,
        definition: super::DefKey::Item(record.key),
        body: BodyKey::Item(record.key),
        error_type: None,
        effect_clause: None,
        trait_effect_bound: None,
        bounds: Default::default(),
        role: None,
        const_intrinsic: None,
        contracts: Vec::new(),
    }
}

pub(super) fn describe_method(
    syntax: &Function,
    function: &mut super::FunctionInfo,
    model: &mut SemanticModel,
) {
    let Some(name) = &syntax.name else { return };
    for (syntax, parameter) in syntax.parameters.iter().zip(&mut function.parameters) {
        if !parameter.signature_prefix.is_empty() {
            continue;
        }
        let label = match &syntax.external_label {
            ParameterLabel::Positional(_) => "_ ".to_owned(),
            ParameterLabel::Implicit => String::new(),
            ParameterLabel::Named(label) => format!("{} ", label.text),
        };
        let binding = syntax
            .binding
            .as_ref()
            .map_or("_", |binding| binding.text.as_str());
        let mode = if parameter.mutable { "var " } else { "" };
        parameter.signature_prefix = format!("{label}{mode}{binding}: ");
    }
    if let Some(declaration) = model
        .declarations
        .iter_mut()
        .rev()
        .find(|declaration| declaration.id == function.definition)
    {
        declaration.signature = super::callable_signature(name.text.as_str(), function, None)
            .label
            .into();
    }
}
