use super::{Body, Scope, expression_span};
use crate::ast::Expr;
use crate::semantic::{
    effects::{CallTarget, Effect},
    model::{BodyKey, DefKey, FunctionInfo, ItemKey, Reference, SemanticModel, SymbolKind},
    records::TypeScope,
    types::{Primitive, Type},
};
use nieve_base::Name;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CollectionImpl {
    pub(super) inputs: Vec<Type>,
    pub(super) function: BodyKey,
}

pub(super) type CollectionImpls = HashMap<(ItemKey, bool), CollectionImpl>;

pub(super) struct CollectionContract {
    pub(super) aliases: Vec<(&'static str, Type)>,
    entries: bool,
    name: &'static str,
}

pub(super) fn collection_contract(
    model: &mut SemanticModel,
    implementation: &crate::ast::CollectionImpl,
    types: &TypeScope,
) -> Option<CollectionContract> {
    let (entries, name, associated): (bool, _, &[_]) = match implementation.trait_name.text.as_str()
    {
        "FromElements" => (false, "from_elements", &["Element"]),
        "FromEntries" => (true, "from_entries", &["Key", "Value"]),
        name => {
            model.report(
                "nv::semantic::collection_impl",
                format!("unknown collection trait `{name}`"),
                implementation.trait_name.span.clone(),
            );
            return None;
        }
    };
    let mut aliases = Vec::new();
    for required in associated {
        let matches: Vec<_> = implementation
            .associated_types
            .iter()
            .filter(|(name, _)| name.text == *required)
            .collect();
        let [(_, ty)] = matches.as_slice() else {
            model.report(
                "nv::semantic::collection_impl",
                format!("expected one associated type `{required}`"),
                implementation.trait_name.span.clone(),
            );
            return None;
        };
        aliases.push((*required, model.resolve_type(ty, &[], None, types)?));
    }
    if implementation.associated_types.len() != associated.len() {
        model.report(
            "nv::semantic::collection_impl",
            "unexpected associated type in collection conformance".into(),
            implementation.trait_name.span.clone(),
        );
        return None;
    }
    Some(CollectionContract {
        aliases,
        entries,
        name,
    })
}

pub(super) fn validate_collection_impl(
    model: &mut SemanticModel,
    record: &super::records::Record,
    implementation: &crate::ast::CollectionImpl,
    contract: &CollectionContract,
    constructor: &FunctionInfo,
    entry: Option<&Type>,
    collection_impls: &mut CollectionImpls,
) {
    let owner = record.key;
    let target = &record.ty;
    let CollectionContract { entries, name, .. } = *contract;
    let inputs: Vec<_> = contract.aliases.iter().map(|(_, ty)| ty.clone()).collect();
    let element = if entries {
        let Some(entry @ Type::Struct(_)) = entry else {
            return;
        };
        entry.with_nominal_arguments(inputs.clone().into())
    } else {
        inputs[0].clone()
    };
    let parameter = Type::Applied(Primitive::Vec, [element].into());
    if implementation
        .constructor
        .name
        .as_ref()
        .is_none_or(|function| function.text != name)
        || !constructor.type_parameters.is_empty()
        || !matches!(constructor.parameters.as_slice(), [arg] if arg.label.is_none() && !arg.has_default && arg.ty.as_ref() == Some(&parameter))
        || constructor.return_type.as_ref() != Some(target)
    {
        model.report(
            "nv::semantic::collection_impl",
            format!("expected `function {name}(_ input: {parameter}) -> Self`"),
            implementation.constructor.span.clone(),
        );
        return;
    }
    match collection_impls.entry((owner, entries)) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(CollectionImpl {
                inputs,
                function: constructor.body,
            });
        }
        std::collections::hash_map::Entry::Occupied(_) => model.report(
            "nv::semantic::collection_impl",
            format!("duplicate `{}` conformance", implementation.trait_name.text),
            implementation.target.span.clone(),
        ),
    }
}

impl SemanticModel {
    pub(super) fn collection(
        &mut self,
        expression: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let Expr::Collection {
            span,
            target,
            entries,
            items,
        } = expression
        else {
            unreachable!();
        };
        let prefix = target
            .as_ref()
            .and_then(|target| target.named())
            .map(|(name, _)| name);
        let explicit = if let Some(target) = target.as_ref().filter(|target| {
            target
                .named()
                .is_some_and(|(_, arguments)| !arguments.is_empty())
        }) {
            Some(self.resolve_type(
                target,
                &body.function.type_parameters,
                body.function.key(),
                scope.resolver,
            )?)
        } else {
            prefix
                .and_then(|name| {
                    scope
                        .resolver
                        .type_named(&super::normalize(name.text.as_str()))
                })
                .cloned()
        };
        let selected = explicit
            .as_ref()
            .or_else(|| prefix.is_none().then_some(expected).flatten());
        let arity = if *entries { 2 } else { 1 };
        let literal_name = if let Some(prefix) = prefix {
            prefix.text
        } else if let Some(selected) = selected {
            Name::new(&selected.to_string())
        } else {
            let kind = if *entries {
                super::LiteralDefault::Entries
            } else {
                super::LiteralDefault::Elements
            };
            self.literal_default(kind, span)?
        };
        let primitive = match selected {
            Some(Type::Applied(primitive, _)) => Some(*primitive),
            Some(Type::Trait(ty)) => ty
                .default_storage
                .and_then(|name| self.core.info(name.as_str()))
                .map(|info| info.primitive),
            Some(_) => None,
            None => {
                let name = super::normalize(literal_name.as_str());
                scope
                    .resolver
                    .builtin_alias(&name)
                    .or_else(|| self.core.info(&name))
                    .map(|info| info.primitive)
            }
        }
        .filter(|primitive| primitive.collection_arity() == Some(arity));
        let custom = if let Some(Type::Struct(shape)) = selected {
            scope
                .resolver
                .collection(shape.key, *entries)
                .map(|implementation| (implementation, shape.key))
        } else {
            None
        };
        let name = literal_name;
        if primitive.is_none() && custom.is_none() {
            self.report(
                "nv::semantic::collection_target",
                format!(
                    "`{name}` cannot be constructed from {}",
                    if *entries { "entries" } else { "elements" }
                ),
                span.clone(),
            );
            return None;
        }
        if let Some(prefix) = prefix {
            let reference = match selected {
                Some(Type::Trait(trait_type)) => {
                    Some((DefKey::Item(trait_type.key), SymbolKind::Trait))
                }
                Some(Type::Struct(shape)) => Some((DefKey::Item(shape.key), SymbolKind::Struct)),
                _ => {
                    let name = super::normalize(prefix.text.as_str());
                    scope
                        .resolver
                        .builtin_alias(&name)
                        .or_else(|| self.core.info(&name))
                        .map(|info| {
                            (
                                DefKey::BuiltinType {
                                    module: info.module,
                                    declaration: info.declaration,
                                },
                                SymbolKind::BuiltinType,
                            )
                        })
                }
            };
            if let Some((target, kind)) = reference
                && !self
                    .references
                    .iter()
                    .any(|reference| reference.span == prefix.span && reference.target == target)
            {
                self.references.push(Reference {
                    span: prefix.span.clone(),
                    target,
                    kind,
                });
            }
        }
        let mut types = custom.map_or_else(
            || vec![None; arity],
            |(implementation, _)| implementation.inputs.iter().cloned().map(Some).collect(),
        );
        let context = match selected.or(expected) {
            Some(Type::Applied(primitive, arguments))
                if primitive.collection_arity() == Some(arity) =>
            {
                Some(arguments.as_ref())
            }
            Some(Type::Trait(trait_type)) if trait_type.arguments.len() == arity => {
                Some(trait_type.arguments.as_slice())
            }
            _ => None,
        };
        if let Some(context) = context {
            for (ty, expected) in types.iter_mut().zip(context) {
                *ty = (!expected.contains_hole()).then(|| expected.clone());
            }
        }
        let errors = self.diagnostics.len();
        let mut diverges = false;
        for item in items {
            for (index, value) in item
                .key
                .iter()
                .chain(std::iter::once(&item.value))
                .enumerate()
            {
                let actual = self.resolve_expected(
                    value,
                    types[index].as_ref(),
                    Body {
                        unreachable: body.unreachable || diverges,
                        ..body
                    },
                    scope,
                );
                match (types[index].as_ref(), actual) {
                    (_, Some(Type::Builtin(Primitive::Never))) => diverges = true,
                    (Some(want), Some(actual)) if want.contains_hole() => {
                        types[index] = Some(actual)
                    }
                    (Some(want), Some(actual)) if !scope.accepts(&actual, want, body.function) => {
                        self.report(
                            "nv::semantic::collection_item_type",
                            format!("expected `{want}`, found `{actual}`"),
                            expression_span(value),
                        );
                    }
                    (None, Some(actual)) => types[index] = Some(actual),
                    _ => {}
                }
            }
        }
        if self.diagnostics.len() != errors {
            return None;
        }
        if diverges {
            return Some(Type::Builtin(Primitive::Never));
        }
        if let Some((implementation, key)) = custom {
            self.record_collection_constructor(implementation.function, Vec::new(), body, span);
            return selected.cloned().or_else(|| Some(Type::record(key, 0)));
        }
        let Some(types): Option<Vec<Type>> = types
            .into_iter()
            .map(|ty| ty.filter(|ty| !ty.contains_hole()))
            .collect::<Option<_>>()
        else {
            self.report(
                "nv::semantic::collection_inference",
                format!("cannot infer type arguments for `{name}`; supply a collection type"),
                span.clone(),
            );
            return None;
        };
        let primitive = primitive.expect("the literal target was checked before its elements");
        use super::OperationRole;
        let operations: &[OperationRole] = match primitive {
            Primitive::HashMap | Primitive::IndexMap | Primitive::HashSet | Primitive::IndexSet => {
                &[OperationRole::Equals, OperationRole::Hash]
            }
            Primitive::TreeMap | Primitive::TreeSet => &[OperationRole::LessThan],
            _ => &[],
        };
        for &role in operations {
            let Some(path) = scope.resolver.operation_role_name(role) else {
                self.report(
                    "nv::semantic::lang_item",
                    format!("missing bundled lang item `{}`", role.name()),
                    span.clone(),
                );
                continue;
            };
            let operation = path.as_str().rsplit("::").next().unwrap_or(path.as_str());
            let key = &types[0];
            let supported = if matches!(key, Type::Parameter { .. }) {
                scope.supports_operation(key, Name::new(operation), body.function)
            } else {
                scope
                    .operation(path.as_str(), Some(key))
                    .is_some_and(|candidates| !candidates.functions.is_empty())
            };
            if !supported {
                self.report(
                    "nv::semantic::collection_key_bound",
                    format!(
                        "`{}` needs the `{operation}` operation to be used in `{primitive_name}`",
                        types[0],
                        primitive_name = Type::Builtin(primitive)
                    ),
                    span.clone(),
                );
            }
        }
        let ty = Type::Applied(primitive, types.clone().into());
        let (role, method) = if *entries {
            (super::LangItem::FromEntries, "from_entries")
        } else {
            (super::LangItem::FromElements, "from_elements")
        };
        if let Some(Type::Trait(construction)) = scope.resolver.lang_type(role)
            && let Some(conformance) = scope
                .resolver
                .trait_implementations(&ty)
                .into_iter()
                .find(|conformance| conformance.trait_type.key == construction.key)
            && let Some((_, constructor)) = conformance
                .methods
                .into_iter()
                .find(|(name, _)| *name == method)
        {
            self.record_collection_constructor(
                constructor,
                types.into_iter().map(Some).collect(),
                body,
                span,
            );
        }
        Some(ty)
    }

    pub(super) fn collection_storage_fix(
        &mut self,
        trait_type: &crate::semantic::types::TraitType,
        binding: &crate::ast::Text,
        method: Name,
        scope: Scope<'_>,
        diagnostic: &crate::Diagnostic,
    ) {
        let Some(storage) = trait_type
            .default_storage
            .and_then(|name| self.core.info(name.as_str()))
            .map(|info| info.primitive)
        else {
            return;
        };
        let methods = scope
            .resolver
            .inherent_methods(super::MethodOwner::Builtin(storage), method);
        if methods.is_empty() {
            return;
        }
        let Some((annotation, let_keyword, mutable)) = self
            .visible_locals(binding.span.start)
            .find(|local| local.name == binding.text)
            .and_then(|local| {
                Some((
                    local.type_annotation.clone()?,
                    local.let_keyword.clone(),
                    local.kind == crate::ast::BindingKind::Var,
                ))
            })
        else {
            return;
        };
        let concrete = Type::Applied(storage, trait_type.arguments.clone().into()).to_string();
        let mut edits = vec![(annotation, concrete.clone())];
        if !mutable
            && methods.iter().all(|&key| {
                scope
                    .resolver
                    .function(key)
                    .parameters
                    .first()
                    .is_some_and(|receiver| receiver.mutable)
            })
        {
            let Some(keyword) = let_keyword else { return };
            edits.push((keyword, "var".into()));
        }
        self.call_fixes.push(crate::semantic::CallFix {
            diagnostic: diagnostic.clone(),
            label: concrete,
            edits,
        });
    }

    fn record_collection_constructor(
        &mut self,
        function: BodyKey,
        substitutions: Vec<Option<Type>>,
        body: Body<'_>,
        span: &std::ops::Range<usize>,
    ) {
        self.use_function(body, function);
        if !body.unreachable {
            self.effects.push(Effect {
                caller: (!body.pure).then_some(body.function.body),
                target: CallTarget {
                    id: function,
                    substitutions,
                    value_errors: None,
                    effect_arguments: Vec::new(),
                    handles_errors: false,
                },
                span: span.clone(),
                delegation: false,
            });
        }
    }
}
