use std::{collections::HashSet, sync::Arc};

use crate::{
    CallFix, Code,
    ast::{Expr, ForLoop},
    semantic::{LangItem, effects::CallTarget, types::TraitType},
};

use super::{
    Body, BodyKey, EffectSet, FunctionInfo, Name, PatternScope, Primitive, Scope, SemanticModel,
    Type, expression_span,
};

struct IteratorCalls {
    item: Type,
    iterator: Option<(BodyKey, EffectSet)>,
    next: (BodyKey, EffectSet),
}

enum IterationError {
    NotIterable,
    Ambiguous,
    MissingLangItem(LangItem),
    MissingNextMethod,
}

impl SemanticModel {
    pub(super) fn resolve_for(
        &mut self,
        loop_: &ForLoop,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if scope.resolver.in_derive() && self.resolve_reflected_loop(loop_, body, scope) {
            return Some(Type::Builtin(Primitive::Unit));
        }
        let iterable = loop_.iterable.as_ref().and_then(|iterable| {
            self.resolve_expression(iterable, body, scope)
                .map(|ty| (ty, expression_span(iterable)))
        });
        let diverges = iterable.as_ref().is_some_and(|(ty, _)| ty.is_never());
        let mut item = None;
        if let Some((receiver, span)) = iterable.filter(|_| !diverges) {
            match scope.iterator_calls(&receiver, body.function) {
                Ok(calls) => {
                    item = Some(calls.item);
                    for (method, effects) in calls.iterator.into_iter().chain([calls.next]) {
                        self.use_function(body, method);
                        if !body.unreachable {
                            self.effects.push(crate::semantic::effects::Effect {
                                caller: (!body.pure).then_some(body.function.body),
                                target: CallTarget {
                                    id: method,
                                    substitutions: Vec::new(),
                                    value_errors: Some(effects),
                                    effect_arguments: Vec::new(),
                                    handles_errors: false,
                                },
                                span: span.clone(),
                                delegation: false,
                            });
                        }
                    }
                }
                Err(IterationError::NotIterable) => {
                    let text = receiver == Type::Builtin(Primitive::String);
                    let message = if text {
                        "`String` is not iterable: choose `.chars()`, `.graphemes()` or `.bytes()`"
                            .to_string()
                    } else {
                        format!("`{receiver}` does not implement `Iterable` or `Iterator`")
                    };
                    let diagnostic = Code::NotIterable.diagnostic(message, span.clone());
                    if text {
                        let simple = loop_.iterable.as_ref().is_some_and(|iterable| {
                            matches!(
                                iterable,
                                Expr::Name(_)
                                    | Expr::Call { .. }
                                    | Expr::Field { .. }
                                    | Expr::String(_)
                            )
                        });
                        for view in ["chars", "graphemes", "bytes"] {
                            let mut edits = vec![(
                                span.end..span.end,
                                format!("{}.{view}()", if simple { "" } else { ")" }),
                            )];
                            if !simple {
                                edits.insert(0, (span.start..span.start, "(".into()));
                            }
                            self.call_fixes.push(CallFix {
                                diagnostic: diagnostic.clone(),
                                label: format!("`.{view}()`"),
                                edits,
                            });
                        }
                    }
                    self.diagnostics.push(diagnostic);
                }
                Err(IterationError::Ambiguous) => self.report(
                    Code::AmbiguousIteration,
                    format!("`{receiver}` has more than one applicable iteration implementation"),
                    span,
                ),
                Err(IterationError::MissingLangItem(role)) => self.missing_lang_item(role, span),
                Err(IterationError::MissingNextMethod) => self.report(
                    Code::LangItem,
                    "missing bundled lang item `iterator_next`".into(),
                    span,
                ),
            }
        }
        let frame = self.loop_frame(loop_.label.as_ref(), body);
        let body = Body {
            loop_frame: Some(&frame),
            unreachable: body.unreachable || diverges,
            ..body
        };
        if let Some(pattern) = &loop_.pattern {
            self.resolve_binding_pattern(
                pattern,
                item.as_ref(),
                PatternScope {
                    body,
                    scope,
                    visible: loop_.body.span.start..loop_.body.scope_end,
                    bindings: &mut HashSet::new(),
                },
                super::PatternRequirement::Iteration,
            );
        }
        self.resolve_block(&loop_.body, body, scope, None);
        Some(Type::Builtin(if diverges {
            Primitive::Never
        } else {
            Primitive::Unit
        }))
    }
}

impl Scope<'_> {
    fn iterator_calls(
        self,
        receiver: &Type,
        caller: &FunctionInfo,
    ) -> Result<IteratorCalls, IterationError> {
        let Some(Type::Trait(iterator)) = self.resolver.lang_type(LangItem::Iterator) else {
            return Err(IterationError::MissingLangItem(LangItem::Iterator));
        };
        let Some(Type::Trait(iterable)) = self.resolver.lang_type(LangItem::Iterable) else {
            return Err(IterationError::MissingLangItem(LangItem::Iterable));
        };
        let instances: Vec<_> = self.instances(receiver, caller).collect();
        let direct = unique(
            instances
                .iter()
                .filter(|instance| instance.key == iterator.key),
        )?;
        let (receiver, next, open) = if let Some(instance) = direct {
            (receiver.clone(), instance.clone(), None)
        } else {
            let instance = unique(
                instances
                    .iter()
                    .filter(|instance| instance.key == iterable.key),
            )?
            .ok_or(IterationError::NotIterable)?;
            let iter_slot = Name::new("Iter");
            let associated = instance
                .associated_type(iter_slot)
                .cloned()
                .or_else(|| {
                    let arguments = instance
                        .arguments
                        .iter()
                        .cloned()
                        .map(Some)
                        .collect::<Vec<_>>();
                    self.resolver
                        .associated_bound(instance.key, iter_slot)?
                        .substitute(&arguments)
                })
                .ok_or(IterationError::NotIterable)?;
            let next = unique(self.instances(&associated, caller).filter(|candidate| {
                candidate.key == iterator.key && candidate.arguments == instance.arguments
            }))?
            .ok_or(IterationError::NotIterable)?;
            let method = self
                .iteration_method(receiver, instance, Name::new("iterator"))
                .ok_or(IterationError::NotIterable)?;
            (associated, next, Some((method, EffectSet::default())))
        };
        let next_name = self
            .resolver
            .trait_method_names(iterator.key)
            .into_iter()
            .find(|name| {
                self.resolver
                    .trait_methods(iterator.key, *name)
                    .iter()
                    .any(|key| {
                        self.resolver.function(*key).role == Some(super::CallableRole::IteratorNext)
                    })
            })
            .ok_or(IterationError::MissingNextMethod)?;
        let method = self
            .iteration_method(&receiver, &next, next_name)
            .ok_or(IterationError::NotIterable)?;
        let effects = next
            .associated_effect(Name::new("Next"))
            .unwrap_or_default();
        let item = next
            .arguments
            .first()
            .cloned()
            .ok_or(IterationError::NotIterable)?;
        Ok(IteratorCalls {
            item,
            iterator: open,
            next: (method, effects),
        })
    }

    fn iteration_method(
        self,
        receiver: &Type,
        instance: &Arc<TraitType>,
        name: Name,
    ) -> Option<BodyKey> {
        self.resolver
            .trait_implementations(receiver)
            .into_iter()
            .find(|implementation| implementation.trait_type == *instance)
            .and_then(|implementation| {
                implementation
                    .methods
                    .into_iter()
                    .find_map(|(method, key)| (name == method).then_some(key))
            })
            .or_else(|| {
                self.resolver
                    .trait_methods(instance.key, name)
                    .into_iter()
                    .next()
            })
    }
}

fn unique<T>(mut items: impl Iterator<Item = T>) -> Result<Option<T>, IterationError> {
    let first = items.next();
    if items.next().is_some() {
        Err(IterationError::Ambiguous)
    } else {
        Ok(first)
    }
}
