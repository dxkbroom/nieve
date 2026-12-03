use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::Diagnostic;

use super::{
    model::{DefKey, FunctionInfo, InferredThrows, SemanticModel},
    types::{EffectSet, Primitive, Type},
};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CallTarget {
    pub(crate) id: usize,
    pub substitutions: Vec<Option<Type>>,
}

impl CallTarget {
    /// The errors a call may throw, given what each callable throws.
    pub(super) fn errors_with(&self, escaping: &dyn Fn(usize) -> EffectSet) -> EffectSet {
        self.each_error(&escaping(self.id)).collect()
    }

    /// The callee's errors with this call's type arguments substituted, one per callee error,
    /// so two errors that substitute to the same type appear twice.
    pub(crate) fn each_error<'a>(
        &'a self,
        callee: &'a EffectSet,
    ) -> impl Iterator<Item = Type> + 'a {
        callee.iter().cloned().filter_map(|ty| match ty {
            Type::Parameter { function, .. } if function == self.id => {
                ty.substitute(&self.substitutions)
            }
            _ => Some(ty),
        })
    }
}

#[derive(Clone)]
pub(super) struct Effect {
    pub caller: Option<usize>,
    pub target: CallTarget,
    pub span: Range<usize>,
    pub delegation: bool,
}

/// The errors each callable declares with `throws`, ignoring `Never`.
pub(super) fn declared(function: &FunctionInfo) -> EffectSet {
    function
        .error_type
        .iter()
        .filter(|&ty| *ty != Type::Builtin(Primitive::Never))
        .cloned()
        .collect()
}

/// Label one file's signatures and calls with what callables throw, and add the inferred
/// `throws` hints of its declarations without one. `escaping` gives what a callable throws.
pub(super) fn label(
    functions: &[FunctionInfo],
    declarations: &[super::resolve::Declared],
    file: usize,
    model: &mut SemanticModel,
    escaping: &dyn Fn(usize) -> EffectSet,
) {
    // The label of declared callable `index`, unless it declares its own `throws` type.
    let label = |index: usize| {
        let (_, declaration, _) = declarations.get(index)?;
        if declaration.error_type.is_some() {
            None
        } else {
            escaping(index).label()
        }
    };

    for (index, (owner, declaration, _)) in declarations.iter().enumerate() {
        if *owner == file
            && let (Some(label), Some(body)) = (label(index), &declaration.body)
        {
            model.inferred_throws.push(InferredThrows {
                offset: body.span.start,
                label,
            });
        }
    }

    let function_indices: HashMap<_, _> = functions
        .iter()
        .enumerate()
        .filter_map(|(index, function)| Some((function.key()?, index)))
        .collect();
    for declaration in &mut model.declarations {
        if let DefKey::Function(key) = declaration.id
            && let Some(label) = function_indices.get(&key).and_then(|&index| label(index))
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
pub(super) fn delegations<'a>(
    function_count: usize,
    models: impl IntoIterator<Item = &'a SemanticModel>,
) -> Vec<Vec<usize>> {
    let mut delegations = vec![Vec::new(); function_count];
    for effect in models.into_iter().flat_map(|model| &model.effects) {
        if effect.delegation
            && let Some(caller) = effect.caller
        {
            delegations[caller].push(effect.target.id);
        }
    }
    delegations
}

/// Report initializer delegation cycles and errors that escape their declaration, for `effects`
/// in order. `escaping` gives what a callable throws.
pub(super) fn check<'a>(
    functions: &[FunctionInfo],
    effects: impl IntoIterator<Item = &'a Effect>,
    delegations: &[Vec<usize>],
    escaping: &dyn Fn(usize) -> EffectSet,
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
                let Some(allowed) = functions[caller].error_type.as_ref() else {
                    continue;
                };
                Some(allowed)
            }
            None => None,
        };
        let thrown = escaping(effect.target.id);
        let errors = effect.target.each_error(&thrown);
        let mut messages: Vec<_> = errors
            .filter_map(|ty| match allowed {
                None => Some(format!(
                    "default or constant expressions cannot throw `{ty}`"
                )),
                Some(allowed) if *allowed != ty => Some(format!(
                    "this expression throws `{ty}`, but the declaration allows `{allowed}`"
                )),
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

fn reaches(from: usize, to: usize, edges: &[Vec<usize>]) -> bool {
    let mut pending = vec![from];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == to {
            return true;
        }
        if seen.insert(node) {
            pending.extend(edges[node].iter().copied());
        }
    }
    false
}
