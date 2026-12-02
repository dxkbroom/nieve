use std::{collections::HashSet, ops::Range};

use crate::Diagnostic;
use crate::ast::Function;

use super::{
    model::{DeclarationId, FunctionInfo, InferredThrows, SemanticModel},
    types::Type,
};

pub(super) enum Cause<'a> {
    Call(CallTarget<'a>),
    Throw(Type<'a>),
}

#[derive(Clone)]
pub(super) struct CallTarget<'a> {
    pub id: usize,
    pub substitutions: Vec<Option<Type<'a>>>,
}

impl<'a> CallTarget<'a> {
    fn errors(&self, escaping: &[HashSet<Type<'a>>]) -> impl Iterator<Item = Type<'a>> {
        escaping[self.id].iter().cloned().filter_map(|ty| match ty {
            Type::Parameter { function, .. } if function == self.id => {
                ty.substitute(&self.substitutions)
            }
            _ => Some(ty),
        })
    }
}

impl<'a> Cause<'a> {
    fn errors(&self, escaping: &[HashSet<Type<'a>>]) -> Vec<Type<'a>> {
        match self {
            Self::Call(target) => target.errors(escaping).collect(),
            Self::Throw(ty) => vec![ty.clone()],
        }
    }
}

pub(super) struct Effect<'a> {
    pub caller: Option<usize>,
    pub cause: Cause<'a>,
    pub span: Range<usize>,
    pub delegation: bool,
}

pub(super) fn check<'a>(
    functions: &[FunctionInfo<'a>],
    declarations: &[(usize, &Function<'a>, Option<usize>)],
    models: &mut [SemanticModel<'a>],
) {
    let mut escaping: Vec<HashSet<_>> = functions
        .iter()
        .map(|function| {
            function
                .error_type
                .iter()
                .filter(|&ty| *ty != Type::Builtin("Never"))
                .cloned()
                .collect()
        })
        .collect();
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
            for error in effect.cause.errors(&escaping) {
                changed |= escaping[caller].insert(error);
            }
        }
    }

    let labels: Vec<_> = declarations
        .iter()
        .enumerate()
        .map(|(index, &(_, declaration, _))| {
            if declaration.error_type.is_some() {
                None
            } else {
                throws_label(escaping[index].iter().cloned())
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
            && let (Some(caller), Cause::Call(target)) = (effect.caller, &effect.cause)
        {
            delegations[caller].push(target.id);
        }
    }

    for model in models {
        for declaration in &mut model.declarations {
            if let DeclarationId::Function(index) = declaration.id
                && let Some(Some(label)) = labels.get(index)
            {
                declaration.signature.to_mut().push(' ');
                declaration.signature.to_mut().push_str(label);
            }
        }
        for call in &mut model.calls {
            if labels.get(call.target.id).is_some_and(Option::is_some)
                && let Some(label) = throws_label(call.target.errors(&escaping))
            {
                call.signature.push(' ');
                call.signature.push_str(&label);
            }
        }
        for effect in &model.effects {
            if effect.delegation
                && let (Some(caller), Cause::Call(target)) = (effect.caller, &effect.cause)
                && reaches(target.id, caller, &delegations)
            {
                model.diagnostics.push(Diagnostic {
                    code: "nv::semantic::initializer_cycle",
                    message: "initializer delegation forms a cycle".into(),
                    span: effect.span.clone(),
                });
            }
            let errors = effect.cause.errors(&escaping);
            let mut messages: Vec<_> = errors.into_iter().filter_map(|ty| {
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

fn throws_label<'a>(errors: impl Iterator<Item = Type<'a>>) -> Option<String> {
    let mut names: Vec<_> = errors.map(|ty| ty.to_string()).collect();
    names.sort_unstable();
    names.dedup();
    (!names.is_empty()).then(|| format!("throws {}", names.join(" | ")))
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
