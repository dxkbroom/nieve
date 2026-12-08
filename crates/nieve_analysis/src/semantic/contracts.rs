pub(crate) mod proof;
pub(crate) mod schema;

pub(crate) use schema::Schema;

use std::fmt;

use nieve_base::{Diagnostic, Name};

use crate::ast::{Annotation, AnnotationContent, Expr, TypeName};

use super::{
    constant::ConstValue,
    types::{Primitive, Type},
};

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
    Negates {
        slot: usize,
    },
    Implies {
        outcome: Outcome,
        slot: usize,
        target: Type,
    },
}

impl Contract {
    pub(super) fn order_key(&self) -> (u8, usize, Outcome, String) {
        match self {
            Self::CallsInPlace { slot, .. } => (0, *slot, Outcome::Normal, String::new()),
            Self::Negates { slot } => (2, *slot, Outcome::Normal, String::new()),
            Self::Implies {
                outcome,
                slot,
                target,
            } => (1, *slot, *outcome, target.to_string()),
        }
    }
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
        self.0.sort_by_cached_key(Contract::order_key);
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

    pub(super) fn negated_slot(&self) -> Option<usize> {
        self.iter().find_map(|contract| match contract {
            Contract::Negates { slot } => Some(*slot),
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
                (Contract::Negates { slot }, Contract::Negates { slot: other }) => slot == other,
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
            let outcome = |outcome| match outcome {
                Outcome::Normal => ".ReturnedNormally".into(),
                Outcome::Bool(value) => format!(".Returned({value})"),
            };
            let implies = |outcome, condition| {
                (
                    "contract::implies",
                    [
                        (Some(Name::new("when")), outcome),
                        (Some(Name::new("condition")), condition),
                    ],
                )
            };
            let name = |slot| slot_name(binding(slot), slot);
            let (path, arguments) = match contract {
                Contract::CallsInPlace { slot, count } => (
                    "contract::calls_in_place",
                    [
                        (None, name(*slot)),
                        (Some(Name::new("count")), format!(".{count:?}")),
                    ],
                ),
                Contract::Negates { slot } => implies(
                    outcome(Outcome::Bool(true)),
                    format!("negated({})", name(*slot)),
                ),
                Contract::Implies {
                    outcome: result,
                    slot,
                    target,
                } => implies(outcome(*result), format!("is<{target}>({})", name(*slot))),
            };
            super::attribute_render::write_application(f, path, arguments)?;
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
    pub(super) span: std::ops::Range<usize>,
}

pub(super) struct Slot<'s> {
    pub(super) name: Option<Name>,
    pub(super) ty: Option<&'s Type>,
}

pub(super) fn decode(
    schema: &Schema,
    annotations: &[Annotation],
    slots: &[Slot<'_>],
    return_type: Option<&Type>,
    intrinsic: Option<super::lang::CallableRole>,
    allows_negation: bool,
    mut resolve: impl FnMut(&TypeName) -> Option<Type>,
) -> (Vec<DeclaredContract>, Vec<Diagnostic>) {
    let mut contracts: Vec<DeclaredContract> = Vec::new();
    let mut diagnostics = Vec::new();
    for (index, annotation) in annotations.iter().enumerate() {
        let Some(signature) = schema.signature(annotation) else {
            continue;
        };
        let result = match &annotation.content {
            AnnotationContent::Arguments(args) => signature.bind(args),
            _ => None,
        }
        .ok_or("arguments do not match the declared contract signature")
        .and_then(|[first, second]| match signature.role {
            schema::Role::CallsInPlace => calls_in_place(
                schema,
                first,
                second,
                slots,
                matches!(
                    intrinsic,
                    Some(super::lang::CallableRole::Try | super::lang::CallableRole::TryReport)
                ),
            ),
            schema::Role::Implies => implication(
                schema,
                first,
                second,
                slots,
                return_type,
                allows_negation,
                &mut resolve,
            ),
        });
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
                        span: annotation.name.span.clone(),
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
    schema: &Schema,
    action: &Expr,
    count: &Expr,
    slots: &[Slot<'_>],
    deferred_intrinsic: bool,
) -> Result<Contract, &'static str> {
    let Expr::Name(name) = action else {
        return Err("the callback argument must name a parameter");
    };
    let slot = parameter_slot(name.text, slots)
        .ok_or("the named callback is not a unique parameter of this callable")?;
    if !deferred_intrinsic && !matches!(slots[slot].ty, Some(Type::Function(_))) {
        return Err("the named parameter must have a function type");
    }
    let count = ConstValue::read(count, &|_| None)
        .ok()
        .and_then(|value| schema.count(value))
        .ok_or("expected an invocation-count case")?;
    Ok(Contract::CallsInPlace { slot, count })
}

fn implication(
    schema: &Schema,
    when: &Expr,
    condition: &Expr,
    slots: &[Slot<'_>],
    return_type: Option<&Type>,
    allows_negation: bool,
    resolve: &mut impl FnMut(&TypeName) -> Option<Type>,
) -> Result<Contract, &'static str> {
    let outcome = ConstValue::read(when, &|_| None)
        .ok()
        .and_then(|value| schema.outcome(value))
        .ok_or("expected an outcome case")?;
    if matches!(outcome, Outcome::Bool(_))
        && !matches!(return_type, Some(Type::Builtin(Primitive::Bool)))
    {
        return Err("a condition on a boolean result requires a `Bool` return type");
    }
    if let Some(name) = schema.negation(condition) {
        let slot = parameter_slot(name.text, slots)
            .ok_or("the negated value must name a unique parameter")?;
        if !allows_negation
            || outcome != Outcome::Bool(true)
            || slots[slot].ty != Some(&Type::Builtin(Primitive::Bool))
        {
            return Err("negation needs an intrinsic, a Boolean parameter, and a true result");
        }
        return Ok(Contract::Negates { slot });
    }
    let (name, ty) = schema
        .type_test(condition)
        .ok_or("the condition must be a constant type test")?;
    let slot = parameter_slot(name.text, slots)
        .ok_or("the tested value is not a unique parameter of this callable")?;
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

fn parameter_slot(name: Name, slots: &[Slot<'_>]) -> Option<usize> {
    let mut matching = slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.name == Some(name));
    let (slot, _) = matching.next()?;
    matching.next().is_none().then_some(slot)
}
