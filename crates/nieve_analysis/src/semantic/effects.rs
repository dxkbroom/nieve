use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::Diagnostic;

use super::{
    model::{BodyKey, DefKey, FunctionInfo, InferredThrows, SemanticModel},
    types::{EffectSet, Primitive, Type},
};

/// Projected body fields used when merging one file's semantic diagnostics.
#[derive(Clone)]
pub(crate) struct ProjectedBodyForDiagnostics {
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) effects: Vec<Effect>,
}

impl ProjectedBodyForDiagnostics {
    pub(crate) fn from_body(body: &SemanticModel) -> Self {
        Self {
            diagnostics: body.diagnostics().to_vec(),
            effects: body.body_effects().to_vec(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CallTarget {
    pub(crate) id: BodyKey,
    pub substitutions: Vec<Option<Type>>,
    /// When set, the call is through a function value and these errors are thrown instead of
    /// looking up a callee.
    pub value_errors: Option<EffectSet>,
    pub(crate) effect_arguments: Vec<(nieve_base::Name, EffectSet)>,
    pub(crate) handles_errors: bool,
}

impl CallTarget {
    /// The errors a call may throw, given what each callable throws.
    pub(super) fn errors_with(&self, escaping: &dyn Fn(BodyKey) -> EffectSet) -> EffectSet {
        let effects = self
            .value_errors
            .clone()
            .unwrap_or_else(|| escaping(self.id));
        self.apply_effects(&effects)
    }

    pub(crate) fn apply_effects(&self, effects: &EffectSet) -> EffectSet {
        let mut result = effects.clone().with_errors(self.each_error(effects));
        if !effects.projections.is_empty() {
            result.clear_projections();
            for &projection in &effects.projections {
                if let Some((_, effect)) = self
                    .effect_arguments
                    .iter()
                    .find(|(name, _)| *name == projection)
                {
                    result.merge(effect);
                } else {
                    result.copy_projection(effects, projection);
                }
            }
        }
        if self.handles_errors {
            result = result.without_errors();
        }
        result
    }

    /// The callee's errors with this call's type arguments substituted, one per callee error,
    /// so two errors that substitute to the same type appear twice.
    fn each_error<'a>(&'a self, callee: &'a EffectSet) -> impl Iterator<Item = Type> + 'a {
        callee
            .iter()
            .filter(|_| !self.handles_errors)
            .cloned()
            .filter_map(|ty| match ty {
                Type::Parameter { ref function, .. }
                    if BodyKey::Function(**function) == self.id =>
                {
                    ty.substitute(&self.substitutions)
                }
                _ => Some(ty),
            })
    }
}

#[derive(Clone)]
pub(crate) struct Effect {
    pub caller: Option<BodyKey>,
    pub target: CallTarget,
    pub span: Range<usize>,
    pub delegation: bool,
}

/// The errors each callable declares with `throws`, ignoring `Never`.
pub(super) fn declared(function: &FunctionInfo) -> EffectSet {
    if let Some(effects) = &function.effect_clause {
        return effects.clone();
    }
    function
        .error_type
        .iter()
        .flat_map(Type::members)
        .filter(|&ty| *ty != Type::Builtin(Primitive::Never))
        .cloned()
        .collect()
}

/// Label one file's signatures and calls with what callables throw, and add the inferred
/// `throws` hints of its declarations without one. `escaping` gives what a callable throws.
pub(super) fn label(
    functions: &[FunctionInfo],
    declarations: &[super::resolve::Declared],
    positions: &HashMap<BodyKey, usize>,
    file: usize,
    model: &mut SemanticModel,
    escaping: &dyn Fn(BodyKey) -> EffectSet,
) {
    // The label of declared callable `index`, unless it declares its own `throws` type.
    let label = |key: BodyKey| {
        let (_, declaration, _) = declarations.get(*positions.get(&key)?)?;
        if declaration.effects.is_some() {
            return None;
        }
        let mut effects = escaping(key);
        if declaration.error_type.is_some() {
            effects = effects.without_errors();
        }
        effects.label()
    };

    for (index, (owner, declaration, _)) in declarations.iter().enumerate() {
        if *owner == file
            && let (Some(label), Some(body)) = (label(functions[index].body), &declaration.body)
        {
            model.inferred_throws.push(InferredThrows {
                offset: body.span.start,
                label,
            });
        }
    }

    for declaration in &mut model.declarations {
        if let DefKey::Function(key) = declaration.id
            && let Some(label) = label(BodyKey::Function(key))
        {
            declaration.signature.to_mut().push(' ');
            declaration.signature.to_mut().push_str(&label);
        }
    }
    for call in &mut model.calls {
        if label(call.target.id).is_some()
            && let Some(label) = call.target.errors_with(escaping).label()
        {
            call.signature.push(' ');
            call.signature.push_str(&label);
        }
    }
}

/// The callables each initializer delegates to, from every effect in `models`.
pub(crate) type Delegations = HashMap<BodyKey, Vec<BodyKey>>;

pub(super) fn delegations<'a>(models: impl IntoIterator<Item = &'a SemanticModel>) -> Delegations {
    let mut delegations = Delegations::new();
    for effect in models.into_iter().flat_map(|model| &model.effects) {
        if effect.delegation
            && let Some(caller) = effect.caller
        {
            delegations
                .entry(caller)
                .or_default()
                .push(effect.target.id);
        }
    }
    delegations
}

/// Report initializer delegation cycles and errors that escape their declaration, for `effects`
/// in order. `escaping` gives what a callable throws.
pub(super) fn check<'a>(
    functions: &[FunctionInfo],
    positions: &HashMap<BodyKey, usize>,
    effects: impl IntoIterator<Item = &'a Effect>,
    delegations: &Delegations,
    escaping: &dyn Fn(BodyKey) -> EffectSet,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for effect in effects {
        if effect.delegation
            && let Some(caller) = effect.caller
            && reaches(effect.target.id, caller, delegations)
        {
            diagnostics.push(Diagnostic {
                code: "nv::semantic::initializer_cycle",
                message: "initializer delegation forms a cycle".into(),
                span: effect.span.clone(),
            });
        }
        let caller = effect.caller.map(|caller| &functions[positions[&caller]]);
        let thrown = effect.target.errors_with(escaping);
        let full_bound = caller.and_then(|caller| caller.effect_clause.as_ref());
        let trait_bound = caller.and_then(|caller| caller.trait_effect_bound.as_ref());
        if let Some(bound) = trait_bound
            && !thrown.within(bound)
        {
            diagnostics.push(Diagnostic {
                code: "nv::semantic::effect_exceeds_bound",
                message: format!(
                    "the implementation exceeds its trait method's effect bound ({})",
                    bound.label().as_deref().unwrap_or("empty")
                ),
                span: effect.span.clone(),
            });
        }
        if thrown.may_suspend()
            && (caller.is_none()
                || full_bound.is_some_and(|allowed| !thrown.without_errors().within(allowed)))
        {
            diagnostics.push(Diagnostic {
                code: "nv::semantic::suspend_not_allowed",
                message: "this expression may suspend where suspension is forbidden".into(),
                span: effect.span.clone(),
            });
        }
        let allowed = caller.and_then(|caller| caller.error_type.as_ref());
        if allowed.is_none() && caller.is_some() && full_bound.is_none() {
            continue;
        }
        let errors = thrown.iter();
        let mut messages: Vec<_> = errors
            .filter_map(|ty| match allowed {
                None if caller.is_none() => Some(format!(
                    "default or constant expressions cannot throw `{ty}`"
                )),
                None if full_bound
                    .is_some_and(|allowed| !allowed.iter().any(|member| member == ty)) =>
                {
                    Some(format!(
                        "this expression throws `{ty}` beyond the declared effect set"
                    ))
                }
                Some(allowed) if !allowed.members().iter().any(|member| member == ty) => {
                    Some(format!(
                        "this expression throws `{ty}`, but the declaration allows `{allowed}`"
                    ))
                }
                _ => None,
            })
            .collect();
        messages.sort();
        for message in messages {
            diagnostics.push(Diagnostic {
                code: "nv::semantic::escaping_error",
                message,
                span: effect.span.clone(),
            });
        }
    }
}

fn reaches(from: BodyKey, to: BodyKey, edges: &Delegations) -> bool {
    let mut pending = vec![from];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == to {
            return true;
        }
        if seen.insert(node) {
            pending.extend(edges.get(&node).into_iter().flatten().copied());
        }
    }
    false
}
