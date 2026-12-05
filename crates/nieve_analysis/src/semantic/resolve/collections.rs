use super::{Body, Scope, differs, expression_span};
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
    inputs: Vec<Type>,
    function: BodyKey,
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
    owner: ItemKey,
    implementation: &crate::ast::CollectionImpl,
    contract: &CollectionContract,
    constructor: &FunctionInfo,
    target: &Type,
    collection_impls: &mut CollectionImpls,
) {
    let CollectionContract { entries, name, .. } = *contract;
    let inputs: Vec<_> = contract.aliases.iter().map(|(_, ty)| ty.clone()).collect();
    let element = if entries {
        Type::Applied(Primitive::Entry, inputs.clone().into())
    } else {
        inputs[0].clone()
    };
    let parameter = Type::Applied(Primitive::List, [element].into());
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
        let expected = if let Some(target) = target.as_ref().filter(|target| {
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
            expected.cloned()
        };
        let name = target
            .as_ref()
            .and_then(|target| target.named().map(|(name, _)| name.text))
            .or(match expected.as_ref() {
                Some(Type::Applied(primitive, _)) => Some(Name::new(primitive.display())),
                Some(Type::Struct(key)) => Some(key.name),
                _ => None,
            })
            .unwrap_or(if *entries {
                Name::new("Map")
            } else {
                Name::new("List")
            });
        let custom = match &expected {
            Some(Type::Struct(key)) if key.name == name => expected.clone().map(|ty| (*key, ty)),
            _ => scope
                .resolver
                .type_named(name.as_str())
                .and_then(|ty| match ty {
                    Type::Struct(key) => Some((*key, ty.clone())),
                    _ => None,
                }),
        }
        .and_then(|(key, ty)| {
            scope
                .resolver
                .collection(key, *entries)
                .map(|implementation| (implementation, ty))
        });
        let supported = if *entries {
            matches!(name.as_str(), "Map" | "IndexMap")
        } else {
            matches!(name.as_str(), "List" | "Set")
        };
        if !supported && custom.is_none() {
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
        let arity = if *entries { 2 } else { 1 };
        let mut types = match &custom {
            Some((implementation, _)) => implementation.inputs.iter().cloned().map(Some).collect(),
            None => vec![None; arity],
        };
        if let Some(Type::Applied(expected, arguments)) = expected
            && expected.display() == name
        {
            for (ty, expected) in types.iter_mut().zip(arguments.iter()) {
                *ty = (*expected != Type::Hole).then(|| expected.clone());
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
                    (Some(want), Some(actual)) if differs(want, &actual) => {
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
        if let Some((implementation, ty)) = custom {
            if !body.unreachable {
                self.effects.push(Effect {
                    caller: (!body.pure).then_some(body.function.body),
                    target: CallTarget {
                        id: implementation.function,
                        substitutions: Vec::new(),
                        value_errors: None,
                        effect_arguments: Vec::new(),
                        handles_errors: false,
                    },
                    span: span.clone(),
                    delegation: false,
                });
            }
            if let Some(target) = target {
                let Type::Struct(key) = ty else {
                    unreachable!()
                };
                self.references.push(Reference {
                    span: target
                        .named()
                        .map(|(name, _)| name.span.clone())
                        .unwrap_or_else(|| target.span.clone()),
                    target: DefKey::Item(key),
                    kind: SymbolKind::Struct,
                });
            }
            return Some(ty);
        }
        let Some(types) = types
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
        let primitive = match name.as_str() {
            "List" => Primitive::List,
            "Set" => Primitive::Set,
            "Map" => Primitive::Map,
            "IndexMap" => Primitive::IndexMap,
            _ => unreachable!("unsupported collection targets are rejected above"),
        };
        Some(Type::Applied(primitive, types))
    }
}
