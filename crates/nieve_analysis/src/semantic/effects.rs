use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::Diagnostic;

use super::{
    model::{DefKey, FunctionInfo, InferredThrows, SemanticModel},
    types::{EffectSet, Primitive, Type},
};

#[derive(Clone)]
pub(super) struct CallTarget {
    pub id: usize,
    pub substitutions: Vec<Option<Type>>,
}

impl CallTarget {
    /// The errors a call may throw, given what each callable throws.
    pub(super) fn errors(&self, escaping: &[EffectSet]) -> EffectSet {
        self.each_error(&escaping[self.id]).collect()
    }

    /// The callee's errors with this call's type arguments substituted, one per callee error,
    /// so two errors that substitute to the same type appear twice.
    pub(super) fn each_error<'a>(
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

/// What every callable throws, by iterating over all calls until nothing changes. A declared
/// `throws` type is final; otherwise a callable throws what its calls throw.
pub(super) fn infer(functions: &[FunctionInfo], models: &[SemanticModel]) -> Vec<EffectSet> {
    let mut escaping: Vec<EffectSet> = functions.iter().map(declared).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for effect in models.iter().flat_map(|model| &model.effects) {
            let Some(caller) = effect.caller else {
                continue;
            };
            if functions[caller].error_type.is_some() {
                continue;
            }
            for error in effect.target.errors(&escaping).iter() {
                changed |= escaping[caller].insert(error.clone());
            }
        }
    }
    escaping
}

/// Label signatures and calls with what callables throw, report initializer delegation cycles,
/// and report errors that escape their declaration.
pub(super) fn report(
    functions: &[FunctionInfo],
    declarations: &[super::resolve::Declared],
    models: &mut [SemanticModel],
    escaping: &[EffectSet],
) {
    let labels: Vec<_> = declarations
        .iter()
        .enumerate()
        .map(|(index, (_, declaration, _))| {
            if declaration.error_type.is_some() {
                None
            } else {
                escaping[index].label()
            }
        })
        .collect();

    for ((file, declaration, _), label) in declarations.iter().zip(&labels) {
        if let (Some(label), Some(body)) = (label, &declaration.body) {
            models[*file].inferred_throws.push(InferredThrows {
                offset: body.span.start,
                label: label.clone(),
            });
        }
    }

    let mut delegations = vec![Vec::new(); functions.len()];
    for effect in models.iter().flat_map(|model| &model.effects) {
        if effect.delegation
            && let Some(caller) = effect.caller
        {
            delegations[caller].push(effect.target.id);
        }
    }

    let function_indices: HashMap<_, _> = functions
        .iter()
        .enumerate()
        .filter_map(|(index, function)| Some((function.key()?, index)))
        .collect();
    for model in models {
        for declaration in &mut model.declarations {
            if let DefKey::Function(key) = declaration.id
                && let Some(Some(label)) = function_indices.get(&key).map(|&index| &labels[index])
            {
                declaration.signature.to_mut().push(' ');
                declaration.signature.to_mut().push_str(label);
            }
        }
        for call in &mut model.calls {
            if labels.get(call.target.id).is_some_and(Option::is_some)
                && let Some(label) = call.target.errors(escaping).label()
            {
                call.signature.push(' ');
                call.signature.push_str(&label);
            }
        }
        for effect in &model.effects {
            if effect.delegation
                && let Some(caller) = effect.caller
                && reaches(effect.target.id, caller, &delegations)
            {
                model.diagnostics.push(Diagnostic {
                    code: "nv::semantic::initializer_cycle",
                    message: "initializer delegation forms a cycle".into(),
                    span: effect.span.clone(),
                });
            }
            let errors = effect.target.each_error(&escaping[effect.target.id]);
            let mut messages: Vec<_> = errors.filter_map(|ty| {
                match effect.caller {
                    None => Some(format!("default or constant expressions cannot throw `{ty}`")),
                    Some(caller) => functions[caller].error_type.as_ref().filter(|allowed| **allowed != ty).cloned()
                        .map(|allowed| format!("this expression throws `{ty}`, but the declaration allows `{allowed}`")),
                }
            }).collect();
            messages.sort();
            for message in messages {
                model.diagnostics.push(Diagnostic {
                    code: "nv::semantic::escaping_error",
                    message,
                    span: effect.span.clone(),
                });
            }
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
