use std::{collections::HashMap, sync::Arc};

use crate::ast::{Constraint, Function, ImplDeclaration};

use super::{
    BodyKey, EffectSet, FunctionInfo, FunctionKey, ItemKey, Name, Scope, SemanticModel, Type,
    TypeLookup, TypeScope,
};
use crate::Code;
use crate::semantic::{module::Modules, source_text::Input, types::TraitType};

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Bounds {
    traits: Vec<(usize, Arc<TraitType>)>,
    effects: Vec<(usize, Name, EffectBound)>,
    operations: Vec<(usize, Name)>,
    fixed_operations: Vec<(Type, Name)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EffectBound {
    NonSuspending,
    Infallible,
}

impl Bounds {
    pub(super) fn resolve(
        constraints: &[Constraint],
        parameters: &[Name],
        owner: FunctionKey,
        model: &mut SemanticModel,
        types: &TypeScope,
        lang_items: &HashMap<super::LangItem, Type>,
    ) -> Self {
        let mut bounds = Self::default();
        for constraint in constraints {
            let subject = constraint.subject.text.as_str();
            let (parameter, projection) = subject
                .split_once("::")
                .map_or((subject, None), |(parameter, projection)| {
                    (parameter, Some(Name::new(projection)))
                });
            let Some(slot) = parameters
                .iter()
                .position(|name| name.as_str() == parameter)
            else {
                model.report(
                    Code::TraitBound,
                    format!("`{parameter}` is not a type parameter"),
                    constraint.subject.span.clone(),
                );
                continue;
            };
            if let Some(projection) = projection {
                let declared = constraint
                    .bound
                    .named()
                    .filter(|(_, arguments)| arguments.is_empty())
                    .and_then(|(name, _)| types.type_named(&super::normalize(name.text.as_str())));
                let Some(bound) = [
                    (super::LangItem::NonSuspending, EffectBound::NonSuspending),
                    (super::LangItem::Infallible, EffectBound::Infallible),
                ]
                .into_iter()
                .find_map(|(role, bound)| {
                    declared
                        .is_some_and(|ty| Some(ty) == lang_items.get(&role))
                        .then_some(bound)
                }) else {
                    model.report(
                        Code::TraitBound,
                        "an associated effect expects a NonSuspending or Infallible bound".into(),
                        constraint.bound.span.clone(),
                    );
                    continue;
                };
                bounds.effects.push((slot, projection, bound));
            } else if let Some((name, arguments)) = constraint.bound.named()
                && arguments.is_empty()
                && name.text.as_str().rsplit("::").next().is_some_and(|name| {
                    name.trim_start()
                        .starts_with(|character: char| character.is_ascii_lowercase())
                })
            {
                bounds.operations.push((slot, name.text));
            } else if let Some(Type::Trait(ty)) =
                model.resolve_type(&constraint.bound, parameters, Some(owner), types)
            {
                bounds.traits.push((slot, ty));
            }
        }
        for &(slot, projection, _) in &bounds.effects {
            if !bounds
                .for_parameter(slot)
                .any(|ty| ty.effect_slots.contains(&projection))
            {
                model.report(
                    Code::TraitBound,
                    format!(
                        "`{}::{projection}` is not an associated effect of a bound",
                        parameters[slot]
                    ),
                    constraints
                        .iter()
                        .find(|constraint| {
                            constraint
                                .subject
                                .text
                                .as_str()
                                .split_once("::")
                                .is_some_and(|(parameter, name)| {
                                    parameter == parameters[slot].as_str()
                                        && name == projection.as_str()
                                })
                        })
                        .map_or(0..0, |constraint| constraint.subject.span.clone()),
                );
            }
        }
        bounds
    }

    fn for_parameter(&self, slot: usize) -> impl Iterator<Item = &Arc<TraitType>> {
        self.traits
            .iter()
            .filter_map(move |(index, ty)| (*index == slot).then_some(ty))
    }

    fn guarantees(&self, slot: usize, name: Name, bound: EffectBound) -> bool {
        self.effects.contains(&(slot, name, bound))
    }

    pub(super) fn effect_projections<'a>(
        &'a self,
        parameters: &'a [Name],
    ) -> impl Iterator<Item = (Name, Name, ItemKey)> + 'a {
        self.traits.iter().flat_map(|(slot, instance)| {
            let subject = parameters[*slot];
            instance
                .effect_slots
                .iter()
                .map(move |effect| (subject, *effect, instance.key))
        })
    }

    pub(super) fn operation(&self, slot: usize, operation: Name) -> bool {
        self.operations.contains(&(slot, operation))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Conformance {
    pub(super) trait_type: Arc<TraitType>,
    pub(super) methods: Vec<(Name, BodyKey)>,
}

pub(super) struct PendingTrait {
    key: ItemKey,
    trait_type: Arc<TraitType>,
    methods: Vec<usize>,
    associated_bounds: Vec<(Name, Type)>,
    parents: Vec<Type>,
}

pub(super) struct PendingImpl<'a> {
    file: usize,
    declaration: &'a ImplDeclaration,
    receiver: Type,
    trait_type: Arc<TraitType>,
    methods: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Traits {
    methods: Vec<(ItemKey, Name, BodyKey)>,
    shapes: Vec<(ItemKey, Arc<TraitType>)>,
    associated_bounds: Vec<(ItemKey, Name, Type)>,
    parents: Vec<(ItemKey, Vec<Type>)>,
    implementations: Vec<Implementation>,
}

struct Implementation {
    file: usize,
    public: bool,
    receiver: Type,
    parameters: usize,
    conformance: Conformance,
}

impl Traits {
    pub(super) fn is_method_signature(&self, method: BodyKey) -> bool {
        self.methods.iter().any(|(_, _, body)| *body == method)
    }

    /// The trait that declares `method`, used so `Self` in a default body can dispatch.
    pub(super) fn declaring_trait(&self, method: BodyKey) -> Option<Arc<TraitType>> {
        let key = self
            .methods
            .iter()
            .find(|(_, _, body)| *body == method)
            .map(|(key, _, _)| *key)?;
        self.shapes
            .iter()
            .find(|(owner, _)| *owner == key)
            .map(|(_, trait_type)| trait_type.clone())
    }

    pub(super) fn method_names(&self, owner: ItemKey) -> Vec<Name> {
        self.methods
            .iter()
            .filter_map(|(key, name, _)| (*key == owner).then_some(*name))
            .collect()
    }

    pub(super) fn methods(&self, owner: ItemKey, name: Name) -> Vec<BodyKey> {
        self.methods
            .iter()
            .filter_map(|(key, method, body)| (*key == owner && *method == name).then_some(*body))
            .collect()
    }

    pub(super) fn parents(&self, key: ItemKey) -> Vec<Type> {
        self.parents
            .iter()
            .find(|(owner, _)| *owner == key)
            .map(|(_, parents)| parents.clone())
            .unwrap_or_default()
    }

    pub(super) fn associated_bound(&self, key: ItemKey, name: Name) -> Option<Type> {
        self.associated_bounds
            .iter()
            .find(|(owner, slot, _)| *owner == key && *slot == name)
            .map(|(_, _, bound)| bound.clone())
    }

    pub(super) fn implementations(
        &self,
        receiver: &Type,
        file: usize,
        modules: &Modules,
    ) -> Vec<Conformance> {
        self.implementations
            .iter()
            .filter_map(|implementation| {
                if !modules.can_access(file, implementation.file)
                    || !(implementation.public || modules.can_impl(file, implementation.file))
                {
                    return None;
                }
                let mut arguments = vec![None; implementation.parameters];
                if !match_receiver(&implementation.receiver, receiver, &mut arguments) {
                    return None;
                }
                let Type::Trait(trait_type) =
                    Type::Trait(implementation.conformance.trait_type.clone())
                        .substitute(&arguments)?
                else {
                    return None;
                };
                Some(Conformance {
                    trait_type,
                    methods: implementation.conformance.methods.clone(),
                })
            })
            .collect()
    }
}

fn is_trait_receiver(receiver: &Type) -> bool {
    matches!(receiver, Type::Trait(_) | Type::Parameter { .. })
        || matches!(
            receiver,
            Type::Associated {
                subject: None,
                name
            } if name.as_str() == "Self"
        )
}

fn match_receiver(pattern: &Type, receiver: &Type, arguments: &mut [Option<Type>]) -> bool {
    let recurse = |left: &[Type], right: &[Type], arguments: &mut [Option<Type>]| {
        left.len() == right.len()
            && left
                .iter()
                .zip(right)
                .all(|(left, right)| match_receiver(left, right, arguments))
    };
    match (pattern, receiver) {
        (Type::Parameter { index, .. }, receiver) if *index < arguments.len() => {
            let variable = &mut arguments[*index];
            if let Some(previous) = variable {
                previous == receiver
            } else {
                *variable = Some(receiver.clone());
                true
            }
        }
        (Type::Applied(left, left_arguments), Type::Applied(right, right_arguments)) => {
            left == right && recurse(left_arguments, right_arguments, arguments)
        }
        (Type::Struct(left), Type::Struct(right))
        | (Type::Enum(left), Type::Enum(right))
        | (Type::Opaque(left), Type::Opaque(right)) => {
            left.key == right.key && recurse(&left.arguments, &right.arguments, arguments)
        }
        (pattern, receiver) => pattern == receiver,
    }
}

type Pending<'a> = (
    Vec<PendingTrait>,
    Vec<PendingImpl<'a>>,
    std::collections::HashSet<usize>,
    HashMap<usize, super::NodePath>,
);

pub(super) fn implementation_binder(file: usize, ordinal: usize) -> FunctionKey {
    FunctionKey {
        attribute: false,
        file: crate::FileId::new(file),
        name: Name::new("impl"),
        overload: ordinal,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect<'a>(
    files: &[Input<'a>],
    types: &[TypeScope],
    modules: &Modules,
    models: &mut [SemanticModel],
    declarations: &mut Vec<(usize, &'a Function, Option<usize>)>,
    function_scopes: &mut HashMap<usize, TypeScope>,
    derived: &'a HashMap<(usize, usize), super::derive::Instance>,
    operation_impls: &std::collections::HashSet<(usize, usize)>,
) -> Pending<'a> {
    let mut definitions = Vec::new();
    let mut implementations = Vec::new();
    let mut functions = std::collections::HashSet::new();
    let mut derived_paths = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for declaration in &ast.traits {
            let Some(Type::Trait(ty)) = types[file].type_named(declaration.name.text.as_str())
            else {
                continue;
            };
            if ty.key.file.index() != file {
                continue;
            }
            let mut scope = types[file].clone();
            scope.insert(
                "Self".into(),
                Type::Associated {
                    subject: None,
                    name: Name::new("Self"),
                },
            );
            for (name, _) in &declaration.associated_types {
                scope.insert(
                    name.text.to_string(),
                    Type::Associated {
                        subject: None,
                        name: name.text,
                    },
                );
            }
            for name in &declaration.associated_effects {
                let mut effect = EffectSet::default();
                effect.insert_projection(name.text);
                scope.effects.insert(name.text, effect);
                scope.effect_owners.insert(name.text, ty.key);
            }
            let mut methods = Vec::new();
            for method in &declaration.methods {
                let index = declarations.len();
                methods.push(index);
                functions.insert(index);
                declarations.push((file, method, None));
                function_scopes.insert(index, scope.clone());
            }
            let binders = declaration
                .type_parameters
                .iter()
                .map(|parameter| parameter.text)
                .collect::<Vec<_>>();
            let owner = FunctionKey {
                attribute: false,
                file: ty.key.file,
                name: ty.key.name,
                overload: usize::MAX,
            };
            let associated_bounds = declaration
                .associated_types
                .iter()
                .filter_map(|(name, bound)| {
                    let bound = models[file].resolve_type(
                        bound.as_ref()?,
                        &binders,
                        Some(owner),
                        &scope,
                    )?;
                    if !matches!(bound, Type::Trait(_)) {
                        models[file].report(
                            Code::TraitBound,
                            "an associated type bound must be a trait".into(),
                            name.span.clone(),
                        );
                        return None;
                    }
                    Some((name.text, bound))
                })
                .collect();
            let parents = declaration
                .parents
                .iter()
                .filter_map(|parent| {
                    let parent_type =
                        models[file].resolve_type(parent, &binders, Some(owner), &scope)?;
                    if !matches!(&parent_type, Type::Trait(parent) if parent.key != ty.key) {
                        models[file].report(
                            Code::TraitBound,
                            "a parent must be a different trait".into(),
                            parent.span.clone(),
                        );
                        return None;
                    }
                    Some(parent_type)
                })
                .collect();
            definitions.push(PendingTrait {
                key: ty.key,
                trait_type: ty.clone(),
                methods,
                associated_bounds,
                parents,
            });
        }
        for (ordinal, declaration) in ast.impls.iter().enumerate() {
            if operation_impls.contains(&(file, ordinal))
                || super::derive::marked(declaration, modules)
            {
                continue;
            }
            let mut scope = types[file].clone();
            let parameters = declaration
                .type_parameters
                .iter()
                .map(|parameter| parameter.text)
                .collect::<Vec<_>>();
            let binder = implementation_binder(file, ordinal);
            let model = &mut models[file];
            let subject =
                model.resolve_type(&declaration.subject, &parameters, Some(binder), &scope);
            let Some(Type::Trait(trait_type)) = subject else {
                if let Some(ty) = subject {
                    model.report(
                        Code::ImplSubject,
                        format!("`{ty}` is not a trait or operation"),
                        declaration.subject.span.clone(),
                    );
                }
                continue;
            };
            let Some(receiver) =
                model.resolve_type(&declaration.target, &parameters, Some(binder), &scope)
            else {
                continue;
            };
            let receiver_file = super::inherent_owner(Some(&receiver)).map(|key| key.file.index());
            if !modules.can_impl(file, trait_type.key.file.index())
                && !receiver_file.is_some_and(|owner| modules.can_impl(file, owner))
            {
                model.report(
                    Code::TraitImpl,
                    "an implementation must belong to the package of its trait or its type".into(),
                    declaration.span.clone(),
                );
                continue;
            }
            scope.insert("Self".into(), receiver.clone());
            let mut trait_type = (*trait_type).clone();
            for (name, value) in &declaration.associated_types {
                if !trait_type.type_slots.contains(&name.text)
                    || trait_type.associated_type(name.text).is_some()
                {
                    model.report(
                        Code::TraitImpl,
                        format!("unexpected or duplicate associated type `{}`", name.text),
                        name.span.clone(),
                    );
                    continue;
                }
                if let Some(ty) = model.resolve_type(value, &parameters, Some(binder), &scope) {
                    scope.insert(name.text.to_string(), ty.clone());
                    trait_type.associated_types.push((name.text, ty));
                }
            }
            for (name, spec) in &declaration.associated_effects {
                if !trait_type.effect_slots.contains(&name.text)
                    || scope.effects.contains_key(&name.text)
                {
                    model.report(
                        Code::TraitImpl,
                        format!("unexpected or duplicate associated effect `{}`", name.text),
                        name.span.clone(),
                    );
                    continue;
                }
                let effects = spec.as_ref().map_or_else(EffectSet::default, |spec| {
                    model.resolve_effects(spec, &parameters, Some(binder), &scope)
                });
                scope.effects.insert(name.text, effects.clone());
                scope.effect_owners.insert(name.text, trait_type.key);
                model.reference_effect(name.text, name.span.clone(), trait_type.key);
                trait_type.associated_effects.push((name.text, effects));
            }
            for &name in &trait_type.type_slots {
                if trait_type.associated_type(name).is_none() {
                    model.report(
                        Code::TraitImpl,
                        format!("missing associated type `{name}`"),
                        declaration.span.clone(),
                    );
                }
            }
            for &name in &trait_type.effect_slots {
                if !scope.effects.contains_key(&name) {
                    model.report(
                        Code::TraitImpl,
                        format!("missing associated effect `{name}`"),
                        declaration.span.clone(),
                    );
                }
            }
            let derived = derived.get(&(file, ordinal));
            let mut methods = Vec::new();
            let declarations_to_add = if let Some(derived) = derived {
                scope = types[derived.template_file].clone();
                scope.insert("Self".into(), receiver.clone());
                scope.insert(derived.parameter.to_string(), receiver.clone());
                if !matches!(
                    model.resolve_type(&derived.trait_type, &[], None, &scope),
                    Some(Type::Trait(template)) if template.arguments == trait_type.arguments
                ) {
                    model.report(
                        Code::TraitImpl,
                        "the derive template does not apply to these trait arguments".into(),
                        declaration.subject.span.clone(),
                    );
                    continue;
                }
                &derived.methods
            } else {
                &declaration.functions
            };
            for (slot, method) in declarations_to_add.iter().enumerate() {
                let index = declarations.len();
                if let Some(derived) = derived {
                    derived_paths.insert(index, derived.path(ordinal, slot));
                }
                methods.push(index);
                functions.insert(index);
                declarations.push((file, method, None));
                function_scopes.insert(index, scope.clone());
            }
            implementations.push(PendingImpl {
                file,
                declaration,
                receiver,
                trait_type: Arc::new(trait_type),
                methods,
            });
        }
    }
    (definitions, implementations, functions, derived_paths)
}

pub(super) fn finish(
    definitions: Vec<PendingTrait>,
    implementations: Vec<PendingImpl<'_>>,
    declarations: &[(usize, &Function, Option<usize>)],
    functions: &mut [FunctionInfo],
    models: &mut [SemanticModel],
    modules: &Modules,
) -> Traits {
    let mut traits = Traits::default();
    for definition in &definitions {
        traits
            .parents
            .push((definition.key, definition.parents.clone()));
        traits
            .shapes
            .push((definition.key, definition.trait_type.clone()));
        traits.associated_bounds.extend(
            definition
                .associated_bounds
                .iter()
                .map(|(name, bound)| (definition.key, *name, bound.clone())),
        );
        for &index in &definition.methods {
            let Some(name) = declarations[index].1.name.as_ref() else {
                continue;
            };
            traits
                .methods
                .push((definition.key, name.text, functions[index].body));
        }
    }
    for implementation in &implementations {
        let Some(definition) = definitions
            .iter()
            .find(|definition| definition.key == implementation.trait_type.key)
        else {
            continue;
        };
        let model = &mut models[implementation.file];
        let mut methods = Vec::new();
        let mut remaining = implementation.methods.clone();
        for &declared in &definition.methods {
            let Some(name) = &declarations[declared].1.name else {
                continue;
            };
            let expected = specialize_method(
                &functions[declared],
                &implementation.receiver,
                &implementation.trait_type,
                |name| implementation.trait_type.associated_effect(name),
            );
            let index = remaining.iter().copied().find(|&index| {
                declarations[index]
                    .1
                    .name
                    .as_ref()
                    .is_some_and(|method| method.text == name.text)
                    && compatible_signature(&expected, &functions[index])
            });
            let Some(index) = index else {
                if declarations[declared].1.body.is_some() {
                    methods.push((name.text, functions[declared].body));
                    continue;
                }
                model.report(
                    Code::TraitImpl,
                    format!(
                        "missing implementation of method `{}` with its declared signature",
                        name.text
                    ),
                    implementation.declaration.span.clone(),
                );
                continue;
            };
            remaining.retain(|&method| method != index);
            let bound = crate::semantic::effects::declared(&expected);
            if !crate::semantic::effects::declared(&functions[index]).within(&bound) {
                model.report(
                    Code::EffectExceedsBound,
                    format!("`{}` exceeds the trait method's effect bound", name.text),
                    declarations[index].1.name.as_ref().unwrap().span.clone(),
                );
            }
            functions[index].trait_effect_bound = Some(bound);
            methods.push((name.text, functions[index].body));
        }
        for index in remaining {
            if let Some(name) = declarations[index].1.name.as_ref() {
                model.report(
                    Code::TraitImpl,
                    format!("`{}` does not match a trait method", name.text),
                    name.span.clone(),
                );
            }
        }
        if traits.implementations.iter().any(|other| {
            other.receiver == implementation.receiver
                && other.conformance.trait_type.key == implementation.trait_type.key
                && other.conformance.trait_type.arguments == implementation.trait_type.arguments
        }) {
            model.report(
                Code::TraitImpl,
                "this trait is already implemented for this type".into(),
                implementation.declaration.span.clone(),
            );
            continue;
        }
        traits.implementations.push(Implementation {
            file: implementation.file,
            public: implementation.declaration.public,
            receiver: implementation.receiver.clone(),
            parameters: implementation.declaration.type_parameters.len(),
            conformance: Conformance {
                trait_type: implementation.trait_type.clone(),
                methods,
            },
        });
    }
    for implementation in &implementations {
        let Some(definition) = definitions
            .iter()
            .find(|definition| definition.key == implementation.trait_type.key)
        else {
            continue;
        };
        let arguments: Vec<_> = implementation
            .trait_type
            .arguments
            .iter()
            .cloned()
            .map(Some)
            .collect();
        for parent in &definition.parents {
            let Some(Type::Trait(parent)) = parent.substitute(&arguments) else {
                continue;
            };
            if !traits
                .implementations(&implementation.receiver, implementation.file, modules)
                .iter()
                .any(|candidate| satisfies(&candidate.trait_type, &parent, false))
            {
                models[implementation.file].report(
                    Code::TraitBound,
                    format!(
                        "`{}` also needs a conformance to `{parent}`",
                        implementation.receiver
                    ),
                    implementation.declaration.span.clone(),
                );
            }
        }
        for (name, bound) in &definition.associated_bounds {
            let Some(ty) = implementation.trait_type.associated_type(*name) else {
                continue;
            };
            let Some(Type::Trait(bound)) = bound.substitute(&arguments) else {
                continue;
            };
            if !matches!(ty, Type::Parameter { .. } | Type::Associated { .. })
                && !traits
                    .implementations(ty, implementation.file, modules)
                    .iter()
                    .any(|candidate| satisfies(&candidate.trait_type, &bound, false))
                && !matches!(ty, Type::Trait(actual) if satisfies(actual, &bound, false))
            {
                models[implementation.file].report(
                    Code::TraitBound,
                    format!(
                        "associated type `{name}` has type `{ty}`, which does not satisfy `{bound}`"
                    ),
                    implementation.declaration.span.clone(),
                );
            }
        }
    }
    traits
}

fn compatible_signature(expected: &FunctionInfo, actual: &FunctionInfo) -> bool {
    expected.parameters.len() == actual.parameters.len()
        && expected
            .parameters
            .iter()
            .zip(&actual.parameters)
            .all(|(expected, actual)| {
                expected.mutable == actual.mutable
                    && expected.label == actual.label
                    && expected.ty.as_ref().map(super::shape_type)
                        == actual.ty.as_ref().map(super::shape_type)
            })
        && expected.return_type.as_ref().map(super::shape_type)
            == actual.return_type.as_ref().map(super::shape_type)
}

fn specialize_method(
    method: &FunctionInfo,
    receiver: &Type,
    trait_type: &TraitType,
    associated_effect: impl Fn(Name) -> Option<EffectSet>,
) -> FunctionInfo {
    let mut method = method.clone();
    let arity = trait_type.arguments.len();
    let substitutions: Vec<_> = trait_type
        .arguments
        .iter()
        .cloned()
        .map(Some)
        .chain(
            method.type_parameters[arity..]
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    Some(Type::Parameter {
                        function: Arc::new(method.key().unwrap()),
                        index,
                        name: *name,
                    })
                }),
        )
        .collect();
    let (fixed, free): (Vec<_>, Vec<_>) = method
        .bounds
        .operations
        .drain(..)
        .partition(|(slot, _)| *slot < arity);
    method.bounds.fixed_operations.extend(
        fixed
            .into_iter()
            .map(|(slot, operation)| (trait_type.arguments[slot].clone(), operation)),
    );
    method.bounds.operations.extend(
        free.into_iter()
            .map(|(slot, operation)| (slot - arity, operation)),
    );
    method.type_parameters.drain(..arity);
    let substitute = |ty: &Type| -> Option<Type> {
        replace_associated(&ty.substitute(&substitutions)?, receiver, trait_type)
    };
    for parameter in &mut method.parameters {
        parameter.ty = parameter.ty.as_ref().and_then(substitute);
    }
    method.return_type = method.return_type.as_ref().and_then(substitute);
    let effects = crate::semantic::effects::declared(&method);
    method.error_type = method.error_type.as_ref().and_then(substitute);
    let mut specialized = effects
        .clone()
        .with_errors(effects.iter().filter_map(substitute));
    specialized.clear_projections();
    for &projection in &effects.projections {
        if let Some(effect) = associated_effect(projection) {
            specialized.merge(&effect);
        } else {
            specialized.insert_projection(projection);
        }
    }
    method.effect_clause = Some(specialized);
    method
}

fn replace_associated(value: &Type, receiver: &Type, trait_type: &TraitType) -> Option<Type> {
    let replace = |ty: &Type| replace_associated(ty, receiver, trait_type);
    Some(match value {
        Type::Associated {
            subject: None,
            name,
        } if name.as_str() == "Self" => receiver.clone(),
        Type::Associated {
            subject: None,
            name,
        } => trait_type
            .associated_type(*name)
            .cloned()
            .unwrap_or_else(|| Type::Associated {
                subject: Some(Box::new(receiver.clone())),
                name: *name,
            }),
        Type::Applied(name, args) => {
            Type::Applied(*name, args.iter().map(replace).collect::<Option<_>>()?)
        }
        Type::Struct(shape) | Type::Enum(shape) | Type::Opaque(shape) => value
            .with_nominal_arguments(shape.arguments.iter().map(replace).collect::<Option<_>>()?),
        Type::Union(members) => {
            Type::union(members.iter().map(replace).collect::<Option<Vec<_>>>()?)
        }
        _ => value.clone(),
    })
}

impl Scope<'_> {
    pub(super) fn accepts(self, actual: &Type, expected: &Type, caller: &FunctionInfo) -> bool {
        if actual.inhabits(expected) {
            return true;
        }
        if let Type::Union(members) = actual {
            return members
                .iter()
                .all(|member| self.accepts(member, expected, caller));
        }
        match expected {
            Type::Trait(trait_type) => self
                .instances(actual, caller)
                .any(|instance| satisfies(&instance, trait_type, true)),
            Type::Union(members) => members
                .iter()
                .any(|member| self.accepts(actual, member, caller)),
            _ => false,
        }
    }

    pub(super) fn coercion(
        self,
        actual: &Type,
        expected: &TraitType,
        caller: &FunctionInfo,
    ) -> Option<Type> {
        self.instances(actual, caller)
            .find(|instance| {
                instance.key == expected.key
                    && expected
                        .arguments
                        .iter()
                        .zip(&instance.arguments)
                        .all(|(wanted, got)| {
                            wanted.contains_hole()
                                || matches!(wanted, Type::Parameter { .. })
                                || wanted == got
                        })
                    && associated_compatible(instance, expected, true)
            })
            .map(Type::Trait)
    }

    pub(super) fn instances(
        self,
        receiver: &Type,
        caller: &FunctionInfo,
    ) -> std::vec::IntoIter<Arc<TraitType>> {
        let instances = match receiver {
            Type::Trait(trait_type) => vec![trait_type.clone()],
            Type::Associated {
                subject: None,
                name,
            } if name.as_str() == "Self" => self
                .resolver
                .declaring_trait(caller.body)
                .into_iter()
                .collect(),
            Type::Parameter { index, .. } => caller
                .bounds
                .for_parameter(*index)
                .map(|instance| {
                    let mut instance = (**instance).clone();
                    for &name in &instance.effect_slots {
                        if instance
                            .associated_effects
                            .iter()
                            .any(|(slot, _)| *slot == name)
                        {
                            continue;
                        }
                        let effect = generic_effect(caller, *index, name);
                        if !effect.is_empty() {
                            instance.associated_effects.push((name, effect));
                        }
                    }
                    Arc::new(instance)
                })
                .collect(),
            _ => self
                .resolver
                .trait_implementations(receiver)
                .into_iter()
                .map(|implementation| implementation.trait_type)
                .collect(),
        };
        if !is_trait_receiver(receiver) {
            return instances.into_iter();
        }
        let mut expanded = instances;
        let mut visited = std::collections::HashSet::new();
        let mut index = 0;
        while let Some(instance) = expanded.get(index) {
            index += 1;
            if !visited.insert(instance.key) {
                continue;
            }
            let args: Vec<_> = instance.arguments.iter().cloned().map(Some).collect();
            for parent in self.resolver.trait_parents(instance.key) {
                if let Some(Type::Trait(parent)) = parent.substitute(&args)
                    && !expanded.contains(&parent)
                {
                    expanded.push(parent);
                }
            }
        }
        expanded.into_iter()
    }

    pub(super) fn trait_member_symbols(
        self,
        receiver: &Type,
        caller: &FunctionInfo,
    ) -> Vec<super::FieldSymbol> {
        let mut symbols = Vec::new();
        let mut add = |name: Name, function: &FunctionInfo| {
            let signature = super::callable_signature(name.as_str(), function, None).label;
            symbols.push(super::FieldSymbol { name, signature });
        };
        if is_trait_receiver(receiver) {
            for instance in self.instances(receiver, caller) {
                let mut names = self.resolver.trait_method_names(instance.key);
                names.sort_unstable();
                names.dedup();
                for name in names {
                    for method in self.resolver.trait_methods(instance.key, name) {
                        let specialized = specialize_method(
                            self.resolver.function(method),
                            receiver,
                            &instance,
                            |effect| instance.associated_effect(effect),
                        );
                        add(name, &specialized);
                    }
                }
            }
        } else {
            for implementation in self.resolver.trait_implementations(receiver) {
                for (name, key) in implementation.methods {
                    add(name, self.resolver.function(key));
                }
            }
        }
        symbols
    }

    pub(super) fn trait_dispatch(
        self,
        receiver: &Type,
        name: Name,
        caller: &FunctionInfo,
    ) -> (Vec<BodyKey>, Vec<FunctionInfo>) {
        self.dispatch_trait(receiver, name, caller, None)
    }

    pub(super) fn dispatch_trait(
        self,
        receiver: &Type,
        name: Name,
        caller: &FunctionInfo,
        provider: Option<ItemKey>,
    ) -> (Vec<BodyKey>, Vec<FunctionInfo>) {
        if !is_trait_receiver(receiver) {
            let mut methods = Vec::new();
            let mut specialized = Vec::new();
            for implementation in self.resolver.trait_implementations(receiver) {
                if provider.is_some_and(|key| implementation.trait_type.key != key) {
                    continue;
                }
                for (method, key) in implementation.methods {
                    if name != method {
                        continue;
                    }
                    methods.push(key);
                    // Default bodies keep `Self` as an associated type; specialize only those.
                    // Impl-provided methods already use the concrete receiver.
                    if self.resolver.declaring_trait(key).is_some() {
                        specialized.push(specialize_method(
                            self.resolver.function(key),
                            receiver,
                            &implementation.trait_type,
                            |effect| implementation.trait_type.associated_effect(effect),
                        ));
                    }
                }
            }
            return (methods, specialized);
        }
        let mut methods = Vec::new();
        let mut specialized = Vec::new();
        for instance in self.instances(receiver, caller) {
            if provider.is_some_and(|key| instance.key != key) {
                continue;
            }
            for method in self.resolver.trait_methods(instance.key, name) {
                methods.push(method);
                specialized.push(specialize_method(
                    self.resolver.function(method),
                    receiver,
                    &instance,
                    |name| instance.associated_effect(name),
                ));
            }
        }
        (methods, specialized)
    }

    pub(super) fn type_bound_failure(
        self,
        bounds: &Bounds,
        substitutions: &[Option<Type>],
        caller: &FunctionInfo,
    ) -> Option<String> {
        for (slot, expected) in &bounds.traits {
            let actual = substitutions.get(*slot)?.as_ref()?;
            let Type::Trait(expected) = Type::Trait(expected.clone()).substitute(substitutions)?
            else {
                continue;
            };
            if !self
                .instances(actual, caller)
                .any(|instance| satisfies(&instance, &expected, false))
            {
                return Some(format!("`{actual}` does not satisfy `{expected}`"));
            }
        }
        None
    }

    pub(super) fn bound_failure(
        self,
        target: &FunctionInfo,
        substitutions: &[Option<Type>],
        caller: &FunctionInfo,
    ) -> Option<(Code, String)> {
        if let Some(message) = self.type_bound_failure(&target.bounds, substitutions, caller) {
            return Some((Code::TraitBound, message));
        }
        for &(slot, name, bound) in &target.bounds.effects {
            let actual = substitutions.get(slot)?.as_ref()?;
            let effect = self.projected_effect(actual, name, caller)?;
            let valid = match bound {
                EffectBound::NonSuspending => !effect.may_suspend(),
                EffectBound::Infallible => !effect.may_throw(),
            };
            if !valid {
                let (code, bound) = match bound {
                    EffectBound::NonSuspending => (Code::SuspendNotAllowed, "NonSuspending"),
                    EffectBound::Infallible => (Code::TraitBound, "Infallible"),
                };
                return Some((
                    code,
                    format!("`{actual}::{name}` does not satisfy `{bound}`"),
                ));
            }
        }
        let operations = target
            .bounds
            .operations
            .iter()
            .filter_map(|&(slot, operation)| Some((substitutions.get(slot)?.as_ref()?, operation)))
            .chain(
                target
                    .bounds
                    .fixed_operations
                    .iter()
                    .map(|(ty, operation)| (ty, *operation)),
            );
        for (actual, operation) in operations {
            if !self.supports_operation(actual, operation, caller) {
                return Some((
                    Code::TraitBound,
                    format!("`{actual}` does not provide operation `{operation}`"),
                ));
            }
        }
        None
    }

    pub(super) fn supports_operation(
        self,
        actual: &Type,
        operation: Name,
        caller: &FunctionInfo,
    ) -> bool {
        if let Type::Parameter { index, .. } = actual
            && caller.bounds.operation(*index, operation)
        {
            return true;
        }
        self.operation(operation.as_str(), Some(actual), caller)
            .or_else(|| {
                let role = super::super::lang::Role::parse(operation.as_str())
                    .and_then(super::OperationRole::from_role)?;
                self.operation(
                    self.resolver.operation_role_name(role)?.as_str(),
                    Some(actual),
                    caller,
                )
            })
            .is_some_and(|operation| !operation.functions.is_empty())
    }

    fn projected_effect(
        self,
        receiver: &Type,
        name: Name,
        caller: &FunctionInfo,
    ) -> Option<EffectSet> {
        self.instances(receiver, caller)
            .find_map(|instance| instance.associated_effect(name))
    }

    pub(super) fn effect_arguments(
        self,
        target: &FunctionInfo,
        substitutions: &[Option<Type>],
        caller: &FunctionInfo,
    ) -> Vec<(Name, EffectSet)> {
        let mut arguments = Vec::new();
        for (slot, trait_type) in &target.bounds.traits {
            let Some(receiver) = substitutions.get(*slot).and_then(Option::as_ref) else {
                continue;
            };
            let Type::Trait(expected) =
                Type::Trait(trait_type.clone()).partially_substitute(substitutions)
            else {
                continue;
            };
            let Some(instance) = self
                .instances(receiver, caller)
                .find(|candidate| satisfies(candidate, &expected, false))
            else {
                continue;
            };
            for &effect in &trait_type.effect_slots {
                let name = Name::new(&format!("{}::{effect}", target.type_parameters[*slot]));
                if let Some(effect) = instance.associated_effect(effect) {
                    arguments.push((name, effect));
                }
            }
        }
        arguments
    }

    pub(super) fn materialize(self, ty: Type, caller: &FunctionInfo) -> Type {
        match ty {
            Type::Associated {
                subject: Some(ref subject),
                name,
            } => self
                .instances(subject, caller)
                .find_map(|instance| instance.associated_type(name).cloned())
                .unwrap_or(ty),
            Type::Struct(ref shape) | Type::Enum(ref shape) | Type::Opaque(ref shape) => ty
                .with_nominal_arguments(
                    shape
                        .arguments
                        .iter()
                        .map(|arg| self.materialize(arg.clone(), caller))
                        .collect(),
                ),
            Type::Applied(primitive, arguments) => Type::Applied(
                primitive,
                arguments
                    .iter()
                    .map(|arg| self.materialize(arg.clone(), caller))
                    .collect(),
            ),
            Type::Union(members) => Type::union(
                members
                    .iter()
                    .map(|member| self.materialize(member.clone(), caller)),
            ),
            _ => ty,
        }
    }
}

fn generic_effect(caller: &FunctionInfo, slot: usize, name: Name) -> EffectSet {
    let mut effect = EffectSet::default();
    let non_suspending = caller
        .bounds
        .guarantees(slot, name, EffectBound::NonSuspending);
    let infallible = caller
        .bounds
        .guarantees(slot, name, EffectBound::Infallible);
    let projection = Name::new(&format!("{}::{name}", caller.type_parameters[slot]));
    if !non_suspending || !infallible {
        effect.insert_projection_with_bounds(projection, non_suspending, infallible);
    }
    effect
}

fn satisfies(actual: &TraitType, expected: &TraitType, dynamic: bool) -> bool {
    actual.key == expected.key
        && actual.arguments == expected.arguments
        && associated_compatible(actual, expected, dynamic)
}

fn associated_compatible(actual: &TraitType, expected: &TraitType, dynamic: bool) -> bool {
    expected
        .associated_types
        .iter()
        .all(|(name, ty)| actual.associated_type(*name) == Some(ty))
        && expected.effect_slots.iter().all(|name| {
            if !dynamic
                && !expected
                    .associated_effects
                    .iter()
                    .any(|(slot, _)| slot == name)
            {
                return true;
            }
            actual
                .associated_effect(*name)
                .zip(expected.associated_effect(*name))
                .is_some_and(|(effect, bound)| effect.within(&bound))
        })
}
