use std::ops::Range;

use crate::{Diagnostic, ast::Argument};

use super::{model::FunctionInfo, resolve::expression_span, types::Type};

pub(super) enum Mismatch<'a> {
    TypeArgumentCount(usize),
    Argument {
        index: usize,
        expected: Type<'a>,
        actual: Type<'a>,
    },
    Inconsistent {
        parameter: usize,
        index: usize,
        expected: Type<'a>,
        actual: Type<'a>,
        inferred_from: Option<usize>,
    },
    CannotInfer(usize),
    Default {
        index: usize,
        expected: Type<'a>,
        actual: Type<'a>,
    },
    Unknown,
}

pub(super) fn match_call<'a>(
    target: &FunctionInfo<'a>,
    explicit: Option<&[Type<'a>]>,
    arguments: &[Option<Type<'a>>],
    slots: &[usize],
) -> Result<Vec<Option<Type<'a>>>, Mismatch<'a>> {
    let mut substitutions = vec![None; target.type_parameters.len()];
    if let Some(explicit) = explicit {
        if explicit.len() != substitutions.len() {
            return Err(Mismatch::TypeArgumentCount(explicit.len()));
        }
        for (slot, ty) in substitutions.iter_mut().zip(explicit) {
            *slot = Some(*ty);
        }
    }
    for (index, (argument, &slot)) in arguments.iter().zip(slots).enumerate() {
        let parameter = &target.parameters[slot];
        let (Some(actual), Some(expected)) = (*argument, parameter.ty) else {
            continue;
        };
        let Type::Parameter { index: slot, .. } = expected else {
            if expected != actual {
                return Err(Mismatch::Argument {
                    index,
                    expected,
                    actual,
                });
            }
            continue;
        };
        if let Some(previous) = substitutions[slot] {
            if previous != actual {
                let inferred_from = if explicit.is_none() {
                    slots[..index]
                        .iter()
                        .zip(arguments)
                        .position(|(&slot, actual)| {
                            target.parameters[slot].ty == Some(expected) && actual.is_some()
                        })
                } else {
                    None
                };
                return Err(Mismatch::Inconsistent {
                    parameter: slot,
                    index,
                    expected: previous,
                    actual,
                    inferred_from,
                });
            }
        } else {
            substitutions[slot] = Some(actual);
        }
    }
    if let Some(slot) = substitutions.iter().position(Option::is_none) {
        if slots.iter().any(|&parameter| {
            matches!(target.parameters[parameter].ty, Some(Type::Parameter { index, .. }) if index == slot)
        }) {
            return Err(Mismatch::Unknown);
        }
        return Err(Mismatch::CannotInfer(slot));
    }
    for (index, parameter) in target.parameters.iter().enumerate() {
        if !slots.contains(&index)
            && let Some(expected) = parameter.ty.and_then(|ty| ty.substitute(&substitutions))
            && let Some(actual) = parameter
                .default_type
                .get()
                .and_then(|ty| ty.substitute(&substitutions))
            && expected != actual
        {
            return Err(Mismatch::Default {
                index,
                expected,
                actual,
            });
        }
    }
    Ok(substitutions)
}

impl Mismatch<'_> {
    pub(super) fn diagnostic(
        self,
        target: &FunctionInfo<'_>,
        call_span: &Range<usize>,
        arguments: &[Argument<'_>],
    ) -> Option<Diagnostic> {
        let argument_span = |index: usize| {
            let argument = &arguments[index];
            argument
                .value
                .as_ref()
                .map_or_else(|| argument.span.clone(), expression_span)
        };
        let (code, message, span) = match self {
            Self::TypeArgumentCount(actual) => {
                let expected = target.type_parameters.len();
                let noun = if expected == 1 {
                    "argument"
                } else {
                    "arguments"
                };
                (
                    "nv::semantic::type_argument_count",
                    format!("expected {expected} type {noun}, found {actual}"),
                    call_span.clone(),
                )
            }
            Self::Argument {
                index,
                expected,
                actual,
            } => (
                "nv::semantic::argument_type",
                format!("expected `{expected}`, found `{actual}`"),
                argument_span(index),
            ),
            Self::Inconsistent {
                parameter,
                index,
                expected,
                actual,
                inferred_from,
            } => {
                let name = target.type_parameters[parameter];
                let expected = if let Some(first) = inferred_from {
                    format!("argument {} inferred `{name}` as `{expected}`", first + 1)
                } else {
                    format!("the explicit type argument sets `{name}` to `{expected}`")
                };
                (
                    "nv::semantic::type_argument_conflict",
                    format!("{expected}, but argument {} has type `{actual}`", index + 1),
                    argument_span(index),
                )
            }
            Self::CannotInfer(parameter) => (
                "nv::semantic::cannot_infer_type_argument",
                format!(
                    "cannot infer `{}` from the arguments. Supply an explicit type argument",
                    target.type_parameters[parameter]
                ),
                call_span.clone(),
            ),
            Self::Default {
                index,
                expected,
                actual,
            } => (
                "nv::semantic::default_argument_type",
                format!(
                    "default for parameter {} has type `{actual}`, expected `{expected}`",
                    index + 1
                ),
                call_span.clone(),
            ),
            Self::Unknown => return None,
        };
        Some(Diagnostic {
            code,
            message,
            span,
        })
    }
}
