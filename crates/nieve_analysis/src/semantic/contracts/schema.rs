//! Trusted signatures needed while callable types are being built.

use std::{collections::HashMap, sync::Arc};

use nieve_base::Name;

use crate::ast::{
    Annotation, Argument, EnumPayload, Expr, ParameterLabel, SourceFile, Text, TypeName,
};

use super::{InvocationCount, Outcome};
use crate::semantic::{
    AttributeTarget,
    constant::ConstValue,
    core,
    def_key::{FunctionKey, function_keys},
    lang::{self, Role},
    module::{Modules, bundled_prefixes, normalize},
    resolve::target_list,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SignatureRole {
    CallsInPlace,
    Implies,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::semantic) struct Signature {
    pub(super) role: SignatureRole,
    labels: [Option<Name>; 2],
    owner: usize,
    name: Name,
    pub(in crate::semantic) function_type: bool,
}

impl Signature {
    pub(super) fn bind<'a>(&self, args: &'a [Argument]) -> Option<[&'a Expr; 2]> {
        let [first, second] = args else { return None };
        let label = |arg: &Argument| arg.label.as_ref().map(|label| label.text);
        (label(first) == self.labels[0] && label(second) == self.labels[1])
            .then_some([first.value.as_ref()?, second.value.as_ref()?])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutcomeCase {
    Returned,
    ReturnedNormally,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct Schema {
    signatures: HashMap<Name, Signature>,
    counts: HashMap<Name, InvocationCount>,
    outcomes: HashMap<Name, OutcomeCase>,
    type_tests: Vec<Name>,
    negations: Vec<Name>,
    predicate_keys: HashMap<Name, FunctionKey>,
}

impl Schema {
    pub(in crate::semantic) fn predicate_key(&self, name: Name) -> Option<FunctionKey> {
        self.predicate_keys
            .get(&Name::new(&normalize(name.as_str())))
            .copied()
    }

    pub(crate) fn predicates(&self) -> Option<(&str, &str)> {
        Some((
            self.type_tests.first()?.as_str(),
            self.negations.first()?.as_str(),
        ))
    }

    pub(in crate::semantic) fn new<'a>(
        files: impl IntoIterator<Item = (usize, &'a str, &'a SourceFile)>,
    ) -> Self {
        let mut schema = Self::default();
        let files: Vec<_> = files.into_iter().collect();
        // The targets attribute is found by its role, under the bundled path rule.
        let targets: std::collections::HashSet<Name> = files
            .iter()
            .flat_map(|&(_, module, ast)| {
                ast.attributes
                    .iter()
                    .filter(|item| lang::role_of(&item.annotations) == Some(Role::AttributeTargets))
                    .flat_map(move |item| {
                        bundled_prefixes(module)
                            .into_iter()
                            .map(move |prefix| Name::new(&format!("{prefix}::{}", item.name.text)))
                    })
            })
            .collect();
        let function_type = Name::new(AttributeTarget::FunctionType.name());
        for (owner, module, ast) in files {
            for declaration in &ast.attributes {
                let role = match lang::role_of(&declaration.annotations) {
                    Some(Role::ContractCallsInPlace) => SignatureRole::CallsInPlace,
                    Some(Role::ContractImplies) => SignatureRole::Implies,
                    _ => continue,
                };
                let [first, second] = declaration.parameters.as_slice() else {
                    continue;
                };
                let label = |parameter: &crate::ast::Parameter| match &parameter.external_label {
                    ParameterLabel::Named(label) => Some(label.text),
                    ParameterLabel::Implicit => parameter.binding.as_ref().map(|name| name.text),
                    ParameterLabel::Positional(_) => None,
                };
                let function_type = declaration.annotations.iter().any(|annotation| {
                    targets.contains(&Name::new(&normalize(annotation.name.text.as_str())))
                        && target_list(annotation)
                            .is_some_and(|targets| targets.contains(&function_type))
                });
                let signature = Signature {
                    role,
                    labels: [label(first), label(second)],
                    owner,
                    name: declaration.name.text,
                    function_type,
                };
                for path in paths(module, declaration.name.text) {
                    schema.signatures.insert(path, signature.clone());
                }
            }
            for item in &ast.enums {
                let Some(role) = lang::role_of(&item.annotations) else {
                    continue;
                };
                for variant in &item.variants {
                    let Some(name) = variant.name.as_ref().map(|name| name.text) else {
                        continue;
                    };
                    let variant_role = lang::role_of(&variant.annotations);
                    match (role, variant_role, &variant.payload) {
                        (Role::ContractCallCount, Some(role), EnumPayload::Unit) => {
                            let count = match role {
                                Role::ContractExactlyOnce => InvocationCount::ExactlyOnce,
                                Role::ContractAtMostOnce => InvocationCount::AtMostOnce,
                                Role::ContractAtLeastOnce => InvocationCount::AtLeastOnce,
                                Role::ContractUnknownCount => InvocationCount::Unknown,
                                _ => continue,
                            };
                            schema.counts.insert(name, count);
                        }
                        (
                            Role::ContractOutcome,
                            Some(Role::ContractReturned),
                            EnumPayload::Positional(_),
                        ) => {
                            schema.outcomes.insert(name, OutcomeCase::Returned);
                        }
                        (
                            Role::ContractOutcome,
                            Some(Role::ContractReturnedNormally),
                            EnumPayload::Unit,
                        ) => {
                            schema.outcomes.insert(name, OutcomeCase::ReturnedNormally);
                        }
                        _ => {}
                    }
                }
            }
            let keys = function_keys(ast.functions.iter().map(|function| {
                (
                    owner,
                    function
                        .name
                        .as_ref()
                        .map_or(Name::new(""), |name| name.text),
                )
            }));
            for (function, key) in ast.functions.iter().zip(keys) {
                let names = match core::annotation(&function.annotations, "compiler::intrinsic") {
                    Some("contract.is") => &mut schema.type_tests,
                    Some("contract.negated") => &mut schema.negations,
                    _ => continue,
                };
                if let Some(name) = &function.name {
                    names.push(name.text);
                    let qualified = paths(module, name.text);
                    for alias in std::iter::once(name.text).chain(qualified.iter().copied()) {
                        schema.predicate_keys.insert(alias, key);
                    }
                    names.extend(qualified);
                }
            }
        }
        schema
    }

    pub(in crate::semantic) fn visible_in(
        self: &Arc<Self>,
        modules: &Modules,
        file: usize,
    ) -> Arc<Self> {
        let mut schema = Arc::clone(self);
        for (&path, signature) in &self.signatures {
            let Some((namespace, _)) = path.as_str().split_once("::") else {
                continue;
            };
            if namespace != "nv"
                && modules
                    .resolve(file, namespace)
                    .is_some_and(|owner| owner != signature.owner)
            {
                Arc::make_mut(&mut schema).signatures.remove(&path);
            }
        }
        let definition = |owner, member| {
            self.signatures
                .values()
                .find(|signature| signature.owner == owner && signature.name == member)
        };
        for (alias, &owner) in &modules.aliases[file] {
            for signature in self
                .signatures
                .values()
                .filter(|signature| signature.owner == owner)
            {
                let name = Name::new(&format!("{alias}::{}", signature.name));
                Arc::make_mut(&mut schema)
                    .signatures
                    .insert(name, signature.clone());
            }
        }
        for import in &modules.selections[file].imports {
            if import.types {
                continue;
            }
            let Some(owner) = import.target else { continue };
            for member in &import.members {
                if let Some(signature) = definition(owner, member.text) {
                    Arc::make_mut(&mut schema)
                        .signatures
                        .insert(member.text, signature.clone());
                }
            }
        }
        schema
    }

    pub(in crate::semantic) fn signature(&self, annotation: &Annotation) -> Option<&Signature> {
        self.signatures
            .get(normalize(annotation.name.text.as_str()).as_str())
    }

    pub(super) fn count(&self, value: ConstValue) -> Option<InvocationCount> {
        match value {
            ConstValue::Variant { name, arguments } if arguments.is_empty() => {
                self.counts.get(&name).copied()
            }
            _ => None,
        }
    }

    pub(super) fn outcome(&self, value: ConstValue) -> Option<Outcome> {
        match value {
            ConstValue::Variant { name, arguments } => {
                match (self.outcomes.get(&name)?, arguments.as_slice()) {
                    (OutcomeCase::Returned, [(None, ConstValue::Boolean(value))]) => {
                        Some(Outcome::Bool(*value))
                    }
                    (OutcomeCase::ReturnedNormally, []) => Some(Outcome::Normal),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(in crate::semantic) fn negation<'a>(&self, expression: &'a Expr) -> Option<&'a Text> {
        let Expr::Call {
            callee: Some(callee),
            arguments,
            type_arguments: None,
            ..
        } = expression
        else {
            return None;
        };
        let Expr::Name(callee) = callee.as_ref() else {
            return None;
        };
        if !self
            .negations
            .contains(&Name::new(&normalize(callee.text.as_str())))
        {
            return None;
        }
        let [
            Argument {
                label: None,
                value: Some(Expr::Name(value)),
                ..
            },
        ] = arguments.as_slice()
        else {
            return None;
        };
        Some(value)
    }

    pub(in crate::semantic) fn type_test<'a>(
        &self,
        expression: &'a Expr,
    ) -> Option<(&'a Text, &'a TypeName)> {
        let (callee, value, ty) = test_call(expression)?;
        self.type_tests
            .contains(&Name::new(&normalize(callee.text.as_str())))
            .then_some((value, ty))
    }
}

pub(super) fn test_call(expression: &Expr) -> Option<(&Text, &Text, &TypeName)> {
    let Expr::Call {
        callee: Some(callee),
        arguments,
        type_arguments: Some(types),
        ..
    } = expression
    else {
        return None;
    };
    let Expr::Name(callee) = callee.as_ref() else {
        return None;
    };
    let [
        Argument {
            label: None,
            value: Some(Expr::Name(value)),
            ..
        },
    ] = arguments.as_slice()
    else {
        return None;
    };
    let [ty] = types.as_slice() else { return None };
    Some((callee, value, ty))
}

fn paths(module: &str, name: Name) -> Vec<Name> {
    bundled_prefixes(module)
        .into_iter()
        .map(|prefix| Name::new(&format!("{prefix}::{name}")))
        .collect()
}
