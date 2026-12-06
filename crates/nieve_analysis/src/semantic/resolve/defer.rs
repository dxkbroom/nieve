use super::{Body, Primitive, Range, Scope, SemanticModel, Type, call_errors};
use crate::ast::Defer;
use crate::semantic::{EffectSet, LangItem, model::CleanupScope};

pub(super) struct Registration<'a> {
    pub(super) declaration: &'a Defer,
    pub(super) effect_start: usize,
    pub(super) reached: bool,
    pub(super) refinements: Vec<super::narrowing::Refinement>,
}

impl SemanticModel {
    pub(super) fn finish_deferred_cleanups(
        &mut self,
        span: &Range<usize>,
        registrations: &[Registration<'_>],
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        if registrations.is_empty() {
            return;
        }
        let mut end = self.effects.len();
        self.cleanup_scopes.push(CleanupScope {
            span: span.clone(),
            last_in_first_out: registrations
                .iter()
                .rev()
                .map(|registration| registration.declaration.span.clone())
                .collect(),
        });
        let mut errors = EffectSet::default();
        for registration in registrations.iter().rev() {
            errors.extend(
                self.effects[registration.effect_start..end]
                    .iter()
                    .flat_map(|effect| call_errors(&effect.target, scope)),
            );
            end = registration.effect_start;
            self.resolve_cleanup(registration, &errors, body, scope);
        }
    }

    fn resolve_cleanup(
        &mut self,
        registration: &Registration<'_>,
        errors: &EffectSet,
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        let defer = registration.declaration;
        let scopes = Scope {
            refinements: &registration.refinements,
            ..scope
        };
        let body = Body {
            defer_depth: body.defer_depth + 1,
            // Check the cleanup even if its registration is unreachable.
            unreachable: false,
            ..body
        };
        if let Some(exit) = &defer.exit {
            let outcome = self.applied_lang_enum(
                scope,
                LangItem::Result,
                vec![
                    Type::Builtin(Primitive::Unit),
                    Type::union(errors.iter().cloned()),
                ],
                &exit.span,
            );
            self.declare_scoped_binding(
                exit.clone(),
                outcome,
                exit.span.end..defer.body.scope_end,
                body,
            );
        }

        let start = self.effects.len();
        self.resolve_block(&defer.body, body, scopes, None);
        let mut illegal = Vec::new();
        for effect in &mut self.effects[start..] {
            let errors: EffectSet = call_errors(&effect.target, scope).into_iter().collect();
            if !errors.is_empty() {
                let types: Vec<_> = errors.iter().map(ToString::to_string).collect();
                illegal.push((effect.span.clone(), types.join(" | ")));
                // This is already diagnosed at its cleanup boundary.
                effect.target.handles_errors = true;
            }
        }
        for (span, label) in illegal {
            self.report(
                "nv::semantic::throw_out_of_defer",
                format!("a `defer` block cannot throw `{label}`; handle the error inside it"),
                span,
            );
        }
        if !registration.reached {
            self.effects.truncate(start);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::Analyzed;
    use indoc::indoc;

    #[test]
    fn lowered_scope_keeps_registration_offsets_in_reverse_order() {
        let source = indoc! {r#"
            function record(_ text: String) -> Unit {}

            function steps() -> Unit {
                defer { record("last"); }
                defer { record("first"); }
            }
        "#};
        let analysis = Analyzed::source(source);
        let [scope] = analysis.model().cleanup_scopes.as_slice() else {
            panic!("expected a cleanup plan for one block");
        };
        let calls: Vec<_> = scope
            .last_in_first_out
            .iter()
            .map(|span| &source[span.clone()])
            .collect();
        assert_eq!(
            calls,
            [
                r#"defer { record("first"); }"#,
                r#"defer { record("last"); }"#
            ]
        );
    }
}
