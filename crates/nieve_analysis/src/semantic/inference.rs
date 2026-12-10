use std::ops::Range;

use crate::{
    Diagnostic,
    ast::{Argument, Expr},
};

use super::{
    model::FunctionInfo,
    resolve::expression_span,
    types::{TraitType, Type},
};

pub(super) enum Mismatch {
    TypeArgumentCount(usize),
    Argument {
        index: usize,
        expected: Type,
        actual: Type,
    },
    Inconsistent {
        parameter: usize,
        index: usize,
        expected: Type,
        actual: Type,
        inferred_from: Option<usize>,
        explicit: bool,
    },
    CannotInfer(usize),
    CannotInferEffect(nieve_base::Name),
    Default {
        index: usize,
        expected: Type,
        actual: Type,
    },
    Unknown,
    Escaping {
        index: usize,
        error: Type,
        expected: Type,
    },
}

pub(super) fn captures_callback_effects(target: &FunctionInfo, expected: &Type) -> bool {
    matches!(expected, Type::Function(function)
        if function.effects.projections.iter().any(|&name| target.generic_effect(name).is_some()))
}

pub(super) fn infer_effect_arguments(
    target: &FunctionInfo,
    arguments: &[Option<Type>],
    slots: &[usize],
) -> Vec<(nieve_base::Name, super::types::EffectSet)> {
    if target.effect_parameters.is_empty() {
        return Vec::new();
    }
    let mut effects: Vec<(_, super::types::EffectSet)> = Vec::new();
    for (actual, &slot) in arguments.iter().zip(slots) {
        if let (Some(Type::Function(actual)), Some(Type::Function(expected))) =
            (actual, target.parameters[slot].ty.as_ref())
        {
            for &name in &expected.effects.projections {
                if target.generic_effect(name).is_none() {
                    continue;
                }
                match effects.iter_mut().find(|(parameter, _)| *parameter == name) {
                    Some((_, existing)) => existing.merge(&actual.effects),
                    None => effects.push((name, actual.effects.clone())),
                }
            }
        }
    }
    effects
}

type TraitCoercion<'a> = dyn Fn(&Type, &TraitType) -> Option<Type> + 'a;

/// Match a literal callable's result against a type written before the token.
pub(super) fn matches_literal_result(target: &FunctionInfo, ty: &Type) -> bool {
    let Some(result) = &target.return_type else {
        return false;
    };
    let mut substitutions = vec![None; target.type_parameters.len()];
    match_argument(
        target,
        None,
        &[],
        &[],
        &mut substitutions,
        0,
        result,
        ty,
        &|_, _| None,
    )
    .is_ok()
        && substitutions.iter().all(Option::is_some)
        && result.substitute(&substitutions).as_ref() == Some(ty)
}

pub(super) fn match_call(
    target: &FunctionInfo,
    explicit: Option<&[Type]>,
    arguments: &[Option<Type>],
    slots: &[usize],
    syntax: &[Argument],
    coerce: &TraitCoercion<'_>,
) -> Result<Vec<Option<Type>>, Mismatch> {
    let substitutions = infer_arguments(target, explicit, arguments, slots, coerce)?;
    if !target.effect_parameters.is_empty() {
        let effects = infer_effect_arguments(target, arguments, slots);
        if let Some((name, _)) = target
            .effect_parameters
            .iter()
            .find(|(name, _)| !effects.iter().any(|(bound, _)| bound == name))
        {
            return Err(Mismatch::CannotInferEffect(*name));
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
        if !slots.iter().zip(syntax).any(|(&slot, argument)| {
            slot == index && !matches!(argument.value, Some(Expr::DefaultArgument(_)))
        }) && let Some(expected) = parameter
            .ty
            .as_ref()
            .and_then(|ty| ty.substitute(&substitutions))
            && let Some(actual) = parameter
                .default_type
                .lock()
                .expect("default type lock")
                .clone()
                .and_then(|ty| ty.substitute(&substitutions))
            && !actual.inhabits(&expected)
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

pub(super) fn infer_arguments(
    target: &FunctionInfo,
    explicit: Option<&[Type]>,
    arguments: &[Option<Type>],
    slots: &[usize],
    coerce: &TraitCoercion<'_>,
) -> Result<Vec<Option<Type>>, Mismatch> {
    let mut substitutions = vec![None; target.type_parameters.len()];
    if let Some(explicit) = explicit {
        if explicit.len() != substitutions.len() {
            return Err(Mismatch::TypeArgumentCount(explicit.len()));
        }
        for (slot, ty) in substitutions.iter_mut().zip(explicit) {
            *slot = Some(ty.clone());
        }
    }
    for (index, (argument, &slot)) in arguments.iter().zip(slots).enumerate() {
        let parameter = &target.parameters[slot];
        let (Some(actual), Some(expected)) = (argument.as_ref(), parameter.ty.as_ref()) else {
            continue;
        };
        match_argument(
            target,
            explicit,
            arguments,
            slots,
            &mut substitutions,
            index,
            expected,
            actual,
            coerce,
        )?;
    }
    Ok(substitutions)
}

#[allow(clippy::too_many_arguments)]
fn match_argument(
    target: &FunctionInfo,
    explicit: Option<&[Type]>,
    arguments: &[Option<Type>],
    slots: &[usize],
    substitutions: &mut [Option<Type>],
    index: usize,
    expected: &Type,
    actual: &Type,
    coerce: &TraitCoercion<'_>,
) -> Result<(), Mismatch> {
    if actual.is_never() {
        return Ok(());
    }
    if let Type::Parameter {
        index: slot,
        ref function,
        ..
    } = *expected
        && target.type_parameter_owner() == Some(**function)
        && let Some(variable) = substitutions.get(slot)
    {
        if let Some(previous) = variable
            && !(explicit.is_none() && previous.is_never())
        {
            if previous != actual && !(explicit.is_some() && actual.inhabits(previous)) {
                let inferred_from = explicit
                    .is_none()
                    .then(|| {
                        slots[..index]
                            .iter()
                            .zip(arguments)
                            .position(|(&slot, actual)| {
                                target.parameters[slot].ty.as_ref() == Some(expected)
                                    && actual.is_some()
                            })
                    })
                    .flatten();
                return Err(Mismatch::Inconsistent {
                    parameter: slot,
                    index,
                    expected: previous.clone(),
                    actual: actual.clone(),
                    inferred_from,
                    explicit: explicit.is_some(),
                });
            }
        } else {
            substitutions[slot] = Some(actual.clone());
        }
        return Ok(());
    }
    if let Type::Trait(wanted) = expected
        && let Some(Type::Trait(got)) = coerce(actual, wanted)
    {
        for (expected, actual) in wanted.arguments.iter().zip(&got.arguments) {
            match_argument(
                target,
                explicit,
                arguments,
                slots,
                substitutions,
                index,
                expected,
                actual,
                coerce,
            )?;
        }
        return Ok(());
    }
    if let (Type::Struct(left), Type::Struct(right))
    | (Type::Enum(left), Type::Enum(right))
    | (Type::Opaque(left), Type::Opaque(right)) = (expected, actual)
        && left.key == right.key
        && left.arguments.len() == right.arguments.len()
    {
        for (expected, actual) in left.arguments.iter().zip(right.arguments.iter()) {
            match_argument(
                target,
                explicit,
                arguments,
                slots,
                substitutions,
                index,
                expected,
                actual,
                coerce,
            )?;
        }
        return Ok(());
    }
    if let (Type::Applied(left, expected), Type::Applied(right, actual)) = (expected, actual)
        && left == right
    {
        for (expected, actual) in expected.iter().zip(actual.iter()) {
            match_argument(
                target,
                explicit,
                arguments,
                slots,
                substitutions,
                index,
                expected,
                actual,
                coerce,
            )?;
        }
        return Ok(());
    }
    if let (Type::Function(wanted), Type::Function(got)) = (expected, actual) {
        if wanted.parameters.len() != got.parameters.len()
            || wanted
                .parameters
                .iter()
                .zip(&got.parameters)
                .any(|(wanted, got)| wanted.label != got.label || wanted.mutable != got.mutable)
        {
            return Err(Mismatch::Argument {
                index,
                expected: expected.clone(),
                actual: actual.clone(),
            });
        }
        for (wanted, got) in wanted.parameters.iter().zip(&got.parameters) {
            match_argument(
                target,
                explicit,
                arguments,
                slots,
                substitutions,
                index,
                &wanted.ty,
                &got.ty,
                coerce,
            )?;
        }
        match_argument(
            target,
            explicit,
            arguments,
            slots,
            substitutions,
            index,
            &wanted.return_type,
            &got.return_type,
            coerce,
        )?;
        if got.return_type.is_never()
            && let Type::Parameter {
                function, index, ..
            } = &wanted.return_type
            && target.type_parameter_owner() == Some(**function)
            && let Some(slot) = substitutions.get_mut(*index)
            && slot.is_none()
        {
            *slot = Some(Type::Builtin(super::types::Primitive::Never));
        }
        if captures_callback_effects(target, expected) {
            return Ok(());
        }
        if let Some(errors) = actual.throws_beyond(expected) {
            return Err(Mismatch::Escaping {
                index,
                error: errors[0].clone(),
                expected: expected.clone(),
            });
        }
        if !got.effects.without_errors().within(&wanted.effects) {
            return Err(Mismatch::Argument {
                index,
                expected: expected.clone(),
                actual: actual.clone(),
            });
        }
        return Ok(());
    }
    if let Some(errors) = actual.throws_beyond(expected) {
        return Err(Mismatch::Escaping {
            index,
            error: errors[0].clone(),
            expected: expected.clone(),
        });
    }
    if actual.inhabits(expected) {
        Ok(())
    } else {
        Err(Mismatch::Argument {
            index,
            expected: expected.clone(),
            actual: actual.clone(),
        })
    }
}

impl Mismatch {
    pub(super) fn diagnostic(
        self,
        target: &FunctionInfo,
        call_span: &Range<usize>,
        arguments: &[Argument],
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
                explicit,
            } => {
                let name = target.type_parameters[parameter];
                let expected = if let Some(first) = inferred_from {
                    format!("argument {} inferred `{name}` as `{expected}`", first + 1)
                } else if explicit {
                    format!("the explicit type argument sets `{name}` to `{expected}`")
                } else {
                    format!("inferred `{name}` as `{expected}`")
                };
                (
                    "nv::semantic::type_argument_conflict",
                    format!("{expected}, but argument {} has type `{actual}`", index + 1),
                    argument_span(index),
                )
            }
            Self::CannotInferEffect(name) => (
                "nv::semantic::effect_inference",
                format!("cannot infer the effect parameter `{name}`"),
                call_span.clone(),
            ),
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
            Self::Escaping {
                index,
                error,
                expected,
            } => {
                let message = match &expected {
                    Type::Function(function) if function.effects.iter().next().is_some() => {
                        format!(
                            "this function throws `{error}`, but the expected type allows `{expected}`"
                        )
                    }
                    _ => format!(
                        "this function throws `{error}`, but the expected type allows no errors"
                    ),
                };
                (
                    "nv::semantic::escaping_error",
                    message,
                    argument_span(index),
                )
            }
            Self::Unknown => return None,
        };
        Some(Diagnostic {
            code,
            message,
            span,
        })
    }
}
