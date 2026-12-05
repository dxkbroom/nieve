pub(crate) mod proof;

use std::fmt;

use nieve_base::{Diagnostic, Name};

use crate::ast::{Annotation, AnnotationContent, Argument, Expr, TypeName};

use super::types::{Primitive, Type};

pub(super) const NAMES: &[&str] = &[
    "contract::calls_in_place",
    "nv::contract::calls_in_place",
    "contract::implies",
    "nv::contract::implies",
];

pub(super) fn is_contract(name: &str) -> bool {
    NAMES.contains(&name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum InvocationCount {
    ExactlyOnce,
    AtMostOnce,
    AtLeastOnce,
    Unknown,
}

impl InvocationCount {
    fn bounds(self) -> (u8, u8) {
        match self {
            Self::ExactlyOnce => (1, 1),
            Self::AtMostOnce => (0, 1),
            Self::AtLeastOnce => (1, 2),
            Self::Unknown => (0, 2),
        }
    }

    fn allows(self, minimum: u8, maximum: u8) -> bool {
        let (low, high) = self.bounds();
        minimum >= low && maximum <= high
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Outcome {
    Normal,
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Contract {
    CallsInPlace {
        slot: usize,
        count: InvocationCount,
    },
    Implies {
        outcome: Outcome,
        slot: usize,
        target: Type,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Contracts(Vec<Contract>);

impl Contracts {
    pub(crate) fn from_declarations(declarations: &[DeclaredContract]) -> Self {
        let mut contracts = Self::default();
        for declaration in declarations {
            contracts.push(declaration.contract.clone());
        }
        contracts
    }

    pub(super) fn push(&mut self, contract: Contract) {
        self.0.push(contract);
        self.0.sort_by_cached_key(|contract| match contract {
            Contract::CallsInPlace { slot, .. } => (0, *slot, Outcome::Normal, String::new()),
            Contract::Implies {
                outcome,
                slot,
                target,
            } => (1, *slot, *outcome, target.to_string()),
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Contract> {
        self.0.iter()
    }

    pub(super) fn invocation(&self, slot: usize) -> Option<InvocationCount> {
        self.0.iter().find_map(|contract| match contract {
            Contract::CallsInPlace {
                slot: callback,
                count,
            } if *callback == slot => Some(*count),
            _ => None,
        })
    }

    pub(super) fn supplies(&self, wanted: &Self) -> bool {
        wanted.0.iter().all(|wanted| {
            self.0.iter().any(|actual| match (actual, wanted) {
                (
                    Contract::CallsInPlace { slot, count },
                    Contract::CallsInPlace {
                        slot: other,
                        count: expected,
                    },
                ) => {
                    let (low, high) = count.bounds();
                    slot == other && expected.allows(low, high)
                }
                (
                    Contract::Implies {
                        outcome,
                        slot,
                        target,
                    },
                    Contract::Implies {
                        outcome: expected,
                        slot: other,
                        target: test,
                    },
                ) => {
                    slot == other
                        && target == test
                        && (outcome == expected || *outcome == Outcome::Normal)
                }
                _ => false,
            })
        })
    }

    pub(super) fn map_types(&self, mut map: impl FnMut(&Type) -> Option<Type>) -> Option<Self> {
        self.0
            .iter()
            .map(|contract| {
                Some(match contract {
                    Contract::Implies {
                        outcome,
                        slot,
                        target,
                    } => Contract::Implies {
                        outcome: *outcome,
                        slot: *slot,
                        target: map(target)?,
                    },
                    other => other.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(Self)
    }

    pub(super) fn render(
        &self,
        f: &mut fmt::Formatter<'_>,
        binding: impl Fn(usize) -> Option<Name>,
    ) -> fmt::Result {
        for contract in &self.0 {
            match contract {
                Contract::CallsInPlace { slot, count } => {
                    let name = slot_name(binding(*slot), *slot);
                    write!(f, "#[contract::calls_in_place({name}, count: .{count:?})] ")?;
                }
                Contract::Implies {
                    outcome,
                    slot,
                    target,
                } => {
                    let name = slot_name(binding(*slot), *slot);
                    let outcome = match outcome {
                        Outcome::Normal => "returned_normally()",
                        Outcome::Bool(true) => "returned(true)",
                        Outcome::Bool(false) => "returned(false)",
                    };
                    write!(
                        f,
                        "#[contract::implies(when: {outcome}, condition: is<{target}>({name}))] "
                    )?;
                }
            }
        }
        Ok(())
    }
}

fn slot_name(name: Option<Name>, slot: usize) -> String {
    name.map_or_else(|| format!("${slot}"), |name| name.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeclaredContract {
    pub(crate) contract: Contract,
    pub(crate) annotation: usize,
}

pub(super) struct Slot<'s> {
    pub(super) name: Option<Name>,
    pub(super) ty: Option<&'s Type>,
}

pub(super) fn decode(
    annotations: &[Annotation],
    slots: &[Slot<'_>],
    return_type: Option<&Type>,
    deferred_intrinsic: bool,
    mut resolve: impl FnMut(&TypeName) -> Option<Type>,
) -> (Vec<DeclaredContract>, Vec<Diagnostic>) {
    let mut contracts: Vec<DeclaredContract> = Vec::new();
    let mut diagnostics = Vec::new();
    for (index, annotation) in annotations.iter().enumerate() {
        let name = annotation.name.text.as_str();
        if !is_contract(name) {
            continue;
        }
        let result = match &annotation.content {
            AnnotationContent::Arguments(args) if name.ends_with("::calls_in_place") => {
                calls_in_place(args, slots, deferred_intrinsic)
            }
            AnnotationContent::Arguments(args) => {
                implication(args, slots, return_type, &mut resolve)
            }
            _ => Err("expected symbolic contract arguments"),
        };
        match result {
            Ok(contract) => {
                let duplicate = contracts.iter().any(|previous| {
                    matches!((&previous.contract, &contract),
                        (Contract::CallsInPlace { slot, .. }, Contract::CallsInPlace { slot: other, .. })
                            if slot == other)
                        || previous.contract == contract
                });
                if duplicate {
                    diagnostics.push(invalid(annotation, "this guarantee is already declared"));
                } else {
                    contracts.push(DeclaredContract {
                        contract,
                        annotation: index,
                    });
                }
            }
            Err(message) => diagnostics.push(invalid(annotation, message)),
        }
    }
    (contracts, diagnostics)
}

fn invalid(annotation: &Annotation, message: &str) -> Diagnostic {
    Diagnostic {
        code: "nv::contract::invalid_contract",
        message: message.into(),
        span: annotation.name.span.clone(),
    }
}

fn calls_in_place(
    args: &[Argument],
    slots: &[Slot<'_>],
    deferred_intrinsic: bool,
) -> Result<Contract, &'static str> {
    let [action, count] = args else {
        return Err("expected a callback parameter and a labeled `count:` argument");
    };
    let Some(Expr::Name(name)) = action.value.as_ref().filter(|_| action.label.is_none()) else {
        return Err("the first argument must name a callback parameter");
    };
    let slot = slots
        .iter()
        .position(|slot| slot.name == Some(name.text))
        .ok_or("the named callback is not a parameter of this callable")?;
    if !deferred_intrinsic && !matches!(slots[slot].ty, Some(Type::Function(_))) {
        return Err("the named parameter must have a function type");
    }
    let Some(Expr::VariantShorthand {
        name,
        type_arguments: None,
        arguments: None,
        ..
    }) = count.value.as_ref().filter(|_| {
        count
            .label
            .as_ref()
            .is_some_and(|label| label.text == "count")
    })
    else {
        return Err("expected `count:` followed by an invocation-count case");
    };
    let count = match name.text.as_str() {
        "ExactlyOnce" => InvocationCount::ExactlyOnce,
        "AtMostOnce" => InvocationCount::AtMostOnce,
        "AtLeastOnce" => InvocationCount::AtLeastOnce,
        "Unknown" => InvocationCount::Unknown,
        _ => return Err("unknown invocation-count case"),
    };
    Ok(Contract::CallsInPlace { slot, count })
}

fn implication(
    args: &[Argument],
    slots: &[Slot<'_>],
    return_type: Option<&Type>,
    resolve: &mut impl FnMut(&TypeName) -> Option<Type>,
) -> Result<Contract, &'static str> {
    let [when, condition] = args else {
        return Err("expected `when:` and `condition:` arguments");
    };
    let labeled =
        |arg: &Argument, name: &str| arg.label.as_ref().is_some_and(|label| label.text == name);
    let Some(Expr::Call {
        callee,
        arguments,
        type_arguments: None,
        ..
    }) = when.value.as_ref().filter(|_| labeled(when, "when"))
    else {
        return Err("expected `when: returned(true)`, `returned(false)`, or `returned_normally()`");
    };
    let outcome = match (callee.as_deref(), arguments.as_slice()) {
        (Some(Expr::Name(name)), []) if name.text == "returned_normally" => Outcome::Normal,
        (Some(Expr::Name(name)), [argument])
            if name.text == "returned" && argument.label.is_none() =>
        {
            let Some(Expr::Boolean(value)) = &argument.value else {
                return Err("`returned` must take `true` or `false`");
            };
            if !matches!(return_type, Some(Type::Builtin(Primitive::Bool))) {
                return Err("a condition on a boolean result requires a `Bool` return type");
            }
            Outcome::Bool(value.text == "true")
        }
        _ => return Err("expected `returned(true)`, `returned(false)`, or `returned_normally()`"),
    };
    let Some((name, ty)) = condition
        .value
        .as_ref()
        .filter(|_| labeled(condition, "condition"))
        .and_then(type_test)
    else {
        return Err("the condition must be a type test `is<T>(parameter)`");
    };
    let slot = slots
        .iter()
        .position(|slot| slot.name == Some(name))
        .ok_or("the tested value is not a parameter of this callable")?;
    let target = resolve(ty).ok_or("cannot resolve the type tested by this contract")?;
    if !target.runtime_testable() {
        return Err("a contract must test a concrete runtime type without type arguments");
    }
    Ok(Contract::Implies {
        outcome,
        slot,
        target,
    })
}

fn type_test(expression: &Expr) -> Option<(Name, &TypeName)> {
    let Expr::Call {
        callee,
        arguments,
        type_arguments: Some(types),
        ..
    } = expression
    else {
        return None;
    };
    let Some(Expr::Name(callee)) = callee.as_deref() else {
        return None;
    };
    if !matches!(callee.text.as_str(), "is" | "nv::control::is") {
        return None;
    }
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let [ty] = types.as_slice() else { return None };
    let Some(Expr::Name(value)) = argument.value.as_ref().filter(|_| argument.label.is_none())
    else {
        return None;
    };
    Some((value.text, ty))
}
