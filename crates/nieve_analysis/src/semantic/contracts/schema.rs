//! Trusted signatures needed while callable types are being built.

use std::{collections::HashMap, sync::Arc};

use nieve_base::Name;

use crate::ast::{
    Annotation, Argument, EnumPayload, Expr, ParameterLabel, SourceFile, Text, TypeName,
};

use super::{InvocationCount, Outcome};
use crate::semantic::{
    constant::ConstValue,
    core, lang,
    module::{Modules, normalize},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    CallsInPlace,
    Implies,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::semantic) struct Signature {
    pub(super) role: Role,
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
}

impl Schema {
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
        for (owner, module, ast) in files {
            let Some(namespace) = module.strip_prefix("lang::") else {
                continue;
            };
            for declaration in &ast.attributes {
                let role = match core::annotation(&declaration.annotations, lang::ATTRIBUTE) {
                    Some("contract_calls_in_place") => Role::CallsInPlace,
                    Some("contract_implies") => Role::Implies,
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
                    let crate::ast::AnnotationContent::Arguments(arguments) = &annotation.content
                    else {
                        return false;
                    };
                    annotation.name.text == "meta::targets"
                        && matches!(arguments.as_slice(), [Argument {
                            value: Some(Expr::Collection { items, .. }),
                            ..
                        }] if items.iter().any(|item| matches!(
                            &item.value, Expr::VariantShorthand { name, .. } if name.text == "FunctionType"
                        )))
                });
                let signature = Signature {
                    role,
                    labels: [label(first), label(second)],
                    owner,
                    name: declaration.name.text,
                    function_type,
                };
                for path in paths(module, namespace, declaration.name.text) {
                    schema.signatures.insert(path, signature.clone());
                }
            }
            for item in &ast.enums {
                let Some(role) = core::annotation(&item.annotations, lang::ATTRIBUTE) else {
                    continue;
                };
                for variant in &item.variants {
                    let Some(name) = variant.name.as_ref().map(|name| name.text) else {
                        continue;
                    };
                    let variant_role = core::annotation(&variant.annotations, lang::ATTRIBUTE);
                    match (role, variant_role, &variant.payload) {
                        ("contract_call_count", Some(role), EnumPayload::Unit) => {
                            let count = match role {
                                "contract_exactly_once" => InvocationCount::ExactlyOnce,
                                "contract_at_most_once" => InvocationCount::AtMostOnce,
                                "contract_at_least_once" => InvocationCount::AtLeastOnce,
                                "contract_unknown_count" => InvocationCount::Unknown,
                                _ => continue,
                            };
                            schema.counts.insert(name, count);
                        }
                        (
                            "contract_outcome",
                            Some("contract_returned"),
                            EnumPayload::Positional(_),
                        ) => {
                            schema.outcomes.insert(name, OutcomeCase::Returned);
                        }
                        (
                            "contract_outcome",
                            Some("contract_returned_normally"),
                            EnumPayload::Unit,
                        ) => {
                            schema.outcomes.insert(name, OutcomeCase::ReturnedNormally);
                        }
                        _ => {}
                    }
                }
            }
            for function in &ast.functions {
                let names = match core::annotation(&function.annotations, "compiler::intrinsic") {
                    Some("contract.is") => &mut schema.type_tests,
                    Some("contract.negated") => &mut schema.negations,
                    _ => continue,
                };
                if let Some(name) = &function.name {
                    names.push(name.text);
                    names.extend(paths(module, namespace, name.text));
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

fn paths(module: &str, namespace: &str, name: Name) -> [Name; 3] {
    [
        Name::new(&format!("{namespace}::{name}")),
        Name::new(&format!("nv::{namespace}::{name}")),
        Name::new(&format!("nv::{module}::{name}")),
    ]
}
