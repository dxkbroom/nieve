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
        let (role, associated, method): (_, &[_], _) = if *entries {
            (
                super::LangItem::FromEntries,
                &["Key", "Value"],
                "from_entries",
            )
        } else {
            (super::LangItem::FromElements, &["Element"], "from_elements")
        };
        let default = match selected {
            Some(Type::Trait(trait_type)) => trait_type.default_storage,
            None if prefix.is_none() => {
                let kind = if *entries {
                    super::LiteralDefault::Entries
                } else {
                    super::LiteralDefault::Elements
                };
                Some(self.literal_default(kind, span)?)
            }
            _ => None,
        };
        let storage = if let Some(path) = default.or_else(|| {
            selected
                .is_none()
                .then(|| prefix.map(|name| name.text))
                .flatten()
        }) {
            collection_type(path, scope, &self.core)
        } else {
            selected.cloned()
        };
        let name = prefix.map_or_else(
            || {
                storage
                    .as_ref()
                    .or(selected)
                    .map_or_else(|| "collection".to_owned(), ToString::to_string)
            },
            |name| name.text.to_string(),
        );
        let custom = if let Some(Type::Struct(shape)) = selected {
            scope.resolver.collection(shape.key, *entries)
        } else {
            None
        };
        let construction = storage.and_then(|storage| {
            let Type::Trait(construction) = scope.resolver.lang_type(role)? else {
                return None;
            };
            let arguments = storage_arguments(&storage)?;
            let mut substitutions: Vec<_> = arguments
                .into_iter()
                .map(|ty| (!ty.contains_hole()).then_some(ty))
                .collect();
            if let Some(Type::Trait(expected)) = selected
                && substitutions.len() == expected.arguments.len()
            {
                for (slot, ty) in substitutions.iter_mut().zip(&expected.arguments) {
                    *slot = (!ty.contains_hole()).then(|| ty.clone());
                }
            } else if let Some(expected) = expected
                && super::method_owner(Some(&storage)) == super::method_owner(Some(expected))
                && let Some(arguments) = storage_arguments(expected)
            {
                for (slot, ty) in substitutions.iter_mut().zip(arguments) {
                    if slot.is_none() && !ty.contains_hole() {
                        *slot = Some(ty);
                    }
                }
            }
            // Bind the unresolved storage parameters through the associated input types.
            // A callable cannot have this synthetic name, so its type parameters stay distinct
            // from the actual type arguments supplied by the caller.
            let binder = std::sync::Arc::new(super::FunctionKey {
                attribute: false,
                file: nieve_base::FileId::new(scope.resolver.source_file()),
                name: Name::new("<collection literal>"),
                overload: 0,
            });
            let arguments = substitutions
                .iter()
                .enumerate()
                .map(|(index, ty)| {
                    ty.clone().unwrap_or_else(|| Type::Parameter {
                        function: binder.clone(),
                        index,
                        name: Name::new("_"),
                    })
                })
                .collect();
            let receiver = apply_storage(&storage, arguments);
            let conformance = scope
                .resolver
                .trait_implementations(&receiver)
                .into_iter()
                .find(|conformance| conformance.trait_type.key == construction.key)?;
            let inputs = associated
                .iter()
                .map(|name| {
                    conformance
                        .trait_type
                        .associated_type(Name::new(name))
                        .cloned()
                })
                .collect::<Option<Vec<_>>>()?;
            let constructor = conformance
                .methods
                .into_iter()
                .find_map(|(name, key)| (name == method).then_some(key))?;
            Some((storage, binder, substitutions, inputs, constructor))
        });
        if construction.is_none() && custom.is_none() {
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
                Some(Type::Opaque(shape)) => Some((DefKey::Item(shape.key), SymbolKind::TypeAlias)),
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
        let mut construction = construction;
        let inputs = custom
            .map(|implementation| implementation.inputs.clone())
            .or_else(|| {
                construction
                    .as_ref()
                    .map(|(_, _, _, inputs, _)| inputs.clone())
            })
            .expect("the literal target was checked before its elements");
        let errors = self.diagnostics.len();
        let mut diverges = false;
        for item in items {
            for (index, value) in item
                .key
                .iter()
                .chain(std::iter::once(&item.value))
                .enumerate()
            {
                let input = &inputs[index];
                let expected = if let Some((_, binder, substitutions, _, _)) = &construction {
                    input.substitute_partial(substitutions, Some(binder))
                } else {
                    input.clone()
                };
                let actual = self.resolve_expected(
                    value,
                    (!matches!(expected, Type::Hole)).then_some(&expected),
                    Body {
                        unreachable: body.unreachable || diverges,
                        ..body
                    },
                    scope,
                );
                let Some(actual) = actual else { continue };
                if actual.is_never() {
                    diverges = true;
                    continue;
                }
                let accepted = if expected.contains_hole()
                    && let Some((_, binder, substitutions, _, _)) = &mut construction
                {
                    super::bind_type_parameters(input, &actual, substitutions, Some(binder)).is_ok()
                } else {
                    scope.accepts(&actual, &expected, body.function)
                };
                if !accepted {
                    self.report(
                        "nv::semantic::collection_item_type",
                        format!("expected `{expected}`, found `{actual}`"),
                        expression_span(value),
                    );
                }
            }
        }
        if self.diagnostics.len() != errors {
            return None;
        }
        if diverges {
            return Some(Type::Builtin(Primitive::Never));
        }
        if let Some(implementation) = custom {
            self.record_collection_constructor(implementation.function, Vec::new(), body, span);
            return selected.cloned();
        }
        let (storage, _, substitutions, _, constructor) =
            construction.expect("the literal target was checked before its elements");
        let Some(arguments) = substitutions.iter().cloned().collect::<Option<Vec<_>>>() else {
            self.report(
                "nv::semantic::collection_inference",
                format!("cannot infer type arguments for `{name}`; supply a collection type"),
                span.clone(),
            );
            return None;
        };
        let result = apply_storage(&storage, arguments.into());
        self.check_opaque_bounds(&result, span.clone(), scope, body.function);
        let function = scope.resolver.function(constructor);
        let mut arguments = vec![None; function.type_parameters.len()];
        if let Some(receiver) = &function.return_type {
            let _ = super::bind_type(receiver, &result, &mut arguments);
        }
        self.record_collection_constructor(constructor, arguments, body, span);
        Some(result)
    }

    pub(super) fn check_opaque_bounds(
        &mut self,
        ty: &Type,
        span: std::ops::Range<usize>,
        scope: Scope<'_>,
        caller: &FunctionInfo,
    ) {
        if let Type::Opaque(shape) = ty
            && let Some(bounds) = scope.resolver.opaque_bounds(shape.key)
            && let Some(message) = scope.type_bound_failure(
                bounds,
                &shape
                    .arguments
                    .iter()
                    .cloned()
                    .map(Some)
                    .collect::<Vec<_>>(),
                caller,
            )
        {
            self.report("nv::semantic::trait_bound", message, span);
        }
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
            .and_then(|name| collection_type(name, scope, &self.core))
        else {
            return;
        };
        let Some(owner) = super::method_owner(Some(&storage)) else {
            return;
        };
        let methods = scope.resolver.inherent_methods(owner, method);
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
        let concrete = apply_storage(&storage, trait_type.arguments.clone().into()).to_string();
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

fn collection_type(name: Name, scope: Scope<'_>, core: &super::CoreTypes) -> Option<Type> {
    let name = super::normalize(name.as_str());
    scope.resolver.type_named(&name).cloned().or_else(|| {
        let info = scope
            .resolver
            .builtin_alias(&name)
            .or_else(|| core.info(&name))?;
        Some(Type::Applied(
            info.primitive,
            vec![Type::Hole; info.parameters.len()].into(),
        ))
    })
}

fn storage_arguments(storage: &Type) -> Option<Vec<Type>> {
    match storage {
        Type::Applied(_, arguments) => Some(arguments.to_vec()),
        Type::Struct(shape) | Type::Enum(shape) | Type::Opaque(shape) => {
            if shape.arguments.is_empty() {
                Some(vec![Type::Hole; shape.arity])
            } else {
                Some(shape.arguments.to_vec())
            }
        }
        _ => None,
    }
}

fn apply_storage(storage: &Type, arguments: std::sync::Arc<[Type]>) -> Type {
    match storage {
        Type::Applied(primitive, _) => Type::Applied(*primitive, arguments),
        _ => storage.with_nominal_arguments(arguments),
    }
}
