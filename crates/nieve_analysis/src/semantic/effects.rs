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
}

impl CallTarget {
    /// The errors a call may throw, given what each callable throws.
    pub(super) fn errors_with(&self, escaping: &dyn Fn(BodyKey) -> EffectSet) -> EffectSet {
        self.each_error(&escaping(self.id)).collect()
    }

    /// The callee's errors with this call's type arguments substituted, one per callee error,
    /// so two errors that substitute to the same type appear twice.
    pub(crate) fn each_error<'a>(
        &'a self,
        callee: &'a EffectSet,
    ) -> impl Iterator<Item = Type> + 'a {
        callee.iter().cloned().filter_map(|ty| match ty {
            Type::Parameter { ref function, .. } if BodyKey::Function(**function) == self.id => {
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
        if declaration.error_type.is_some() {
            None
        } else {
            escaping(key).label()
        }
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
        let allowed = match effect.caller {
            Some(caller) => {
                let Some(allowed) = functions[positions[&caller]].error_type.as_ref() else {
                    continue;
                };
                Some(allowed)
            }
            None => None,
        };
        let thrown = effect
            .target
            .value_errors
            .clone()
            .unwrap_or_else(|| escaping(effect.target.id));
        let errors = effect.target.each_error(&thrown);
        let mut messages: Vec<_> = errors
            .filter_map(|ty| match allowed {
                None => Some(format!(
                    "default or constant expressions cannot throw `{ty}`"
                )),
                Some(allowed) if !allowed.members().iter().any(|member| member == &ty) => {
                    Some(format!(
                        "this expression throws `{ty}`, but the declaration allows `{allowed}`"
                    ))
                }
                Some(_) => None,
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
