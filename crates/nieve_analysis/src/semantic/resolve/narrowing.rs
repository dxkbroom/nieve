use super::{
    Body, BodyKey, DefKey, Name, Primitive, Range, Scope, SemanticModel, Type, differs,
    expression_span,
};
use crate::ast::{Argument, BindingKind, Expr};
use crate::semantic::contracts::{Contract, Contracts, Outcome};

#[derive(Clone, PartialEq, Eq)]
struct Place {
    root: DefKey,
    fields: Vec<Name>,
    mutable: bool,
}

#[derive(Clone)]
pub(crate) struct Refinement {
    place: Place,
    ty: Type,
}

impl Refinement {
    pub(super) fn can_change(&self) -> bool {
        self.place.mutable
    }

    pub(super) fn touches(&self, writes: &[DefKey]) -> bool {
        writes.contains(&self.place.root)
    }
}

#[derive(Clone, Default)]
pub(super) struct Facts {
    pub(super) on_true: Vec<Refinement>,
    pub(super) on_false: Vec<Refinement>,
    pub(super) on_return: Vec<Refinement>,
}

#[derive(Clone)]
pub(crate) struct RefinementCall {
    span: Range<usize>,
    facts: Facts,
    negated: Option<Range<usize>>,
}

pub(super) fn with_facts(existing: &[Refinement], new: &[Refinement]) -> Vec<Refinement> {
    let mut active = existing.to_vec();
    for fact in new {
        active.retain(|previous| previous.place != fact.place);
        active.push(fact.clone());
    }
    active
}

fn intersection(value: &Type, tested: &Type) -> Type {
    if value.inhabits(tested) {
        value.clone()
    } else if tested.inhabits(value) {
        tested.clone()
    } else {
        Type::union(
            value
                .members()
                .iter()
                .filter(|member| member.inhabits(tested))
                .cloned(),
        )
    }
}

fn exclude(value: &Type, tested: &Type) -> Type {
    Type::union(
        value
            .members()
            .iter()
            .filter(|member| !member.inhabits(tested))
            .cloned(),
    )
}

impl SemanticModel {
    fn root_place(&self, expression: &Expr, body: Body<'_>) -> Option<(Place, Type)> {
        let name = match expression {
            Expr::Name(name) => name.clone(),
            Expr::Dollar {
                kind: crate::ast::DollarKind::Implicit(index),
                span,
            } => crate::ast::Text {
                text: super::implicit_parameter_name(*index),
                span: span.clone(),
            },
            _ => return None,
        };
        let (root, ty, mutable) = if let Some(local) = self
            .visible_locals(name.span.start)
            .find(|local| local.name == name.text)
        {
            (local.key, local.ty.clone()?, local.kind == BindingKind::Var)
        } else {
            let index = (*body.function.bindings.get(&name.text)?)?;
            if index >= body.parameters {
                return None;
            }
            let parameter = body.function.parameters.get(index)?;
            (
                parameter.binding_id?,
                parameter.ty.clone()?,
                parameter.mutable,
            )
        };
        Some((
            Place {
                root,
                fields: Vec::new(),
                mutable,
            },
            ty,
        ))
    }

    fn stable_place(
        &self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<(Place, Type)> {
        let (place, ty) = if let Expr::Field { base, name, .. } = expression {
            let (mut place, base_ty) = self.stable_place(base, body, scope)?;
            let Type::Struct(shape) = base_ty else {
                return None;
            };
            let key = shape.key;
            let builder = scope.resolver.function(BodyKey::Item(key));
            let (index, field) = builder
                .parameters
                .iter()
                .enumerate()
                .find(|(_, field)| field.label == Some(name.text))?;
            if *scope.resolver.mutable_fields(key)?.get(index)? {
                return None;
            }
            place.fields.push(name.text);
            (place, shape.member_type(field.ty.as_ref())?)
        } else {
            self.root_place(expression, body)?
        };
        let ty = scope
            .refinements
            .iter()
            .rev()
            .find(|fact| fact.place == place)
            .map_or(ty, |fact| fact.ty.clone());
        Some((place, ty))
    }

    pub(super) fn refined_type(
        &self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if scope.refinements.is_empty() {
            return None;
        }
        let (place, _) = self.stable_place(expression, body, scope)?;
        scope
            .refinements
            .iter()
            .rev()
            .find(|fact| fact.place == place)
            .map(|fact| fact.ty.clone())
    }

    pub(super) fn track_write(&mut self, target: &Expr, body: Body<'_>) {
        let mut root = target;
        while let Expr::Field { base, .. } = root {
            root = base;
        }
        if let Some((place, _)) = self.root_place(root, body) {
            self.place_writes.push(place.root);
        }
    }

    pub(super) fn facts_for(&self, expression: &Expr) -> Facts {
        self.facts_at(&expression_span(expression))
    }

    fn facts_at(&self, span: &Range<usize>) -> Facts {
        let Some(call) = self
            .refinement_calls
            .iter()
            .rev()
            .find(|call| call.span == *span)
        else {
            return Facts::default();
        };
        if let Some(negated) = &call.negated {
            let mut facts = self.facts_at(negated);
            std::mem::swap(&mut facts.on_true, &mut facts.on_false);
            facts
        } else {
            call.facts.clone()
        }
    }

    pub(super) fn record_type_test(
        &mut self,
        span: &Range<usize>,
        argument: Option<&Expr>,
        ty: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        let Some(ty) = ty else { return };
        if !ty.runtime_testable() {
            self.report(
                "nv::semantic::type_test_unsupported",
                format!(
                    "`{ty}` cannot be tested at runtime; use a concrete type without type arguments"
                ),
                span.clone(),
            );
            return;
        }
        let Some((place, current)) =
            argument.and_then(|value| self.stable_place(value, body, scope))
        else {
            return;
        };
        self.refinement_calls.push(RefinementCall {
            span: span.clone(),
            facts: Facts {
                on_true: vec![Refinement {
                    place: place.clone(),
                    ty: intersection(&current, ty),
                }],
                on_false: vec![Refinement {
                    place,
                    ty: exclude(&current, ty),
                }],
                on_return: Vec::new(),
            },
            negated: None,
        });
    }

    pub(super) fn record_implications(
        &mut self,
        span: &Range<usize>,
        arguments: &[Argument],
        slots: &[usize],
        contracts: &Contracts,
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        let mut facts = Facts::default();
        for contract in contracts.iter() {
            let Contract::Implies {
                outcome,
                slot,
                target,
            } = contract
            else {
                continue;
            };
            let Some(index) = slots.iter().position(|candidate| candidate == slot) else {
                continue;
            };
            let Some((place, current)) = arguments[index]
                .value
                .as_ref()
                .and_then(|value| self.stable_place(value, body, scope))
            else {
                continue;
            };
            let fact = Refinement {
                place,
                ty: intersection(&current, target),
            };
            match outcome {
                Outcome::Normal => {
                    facts.on_true.push(fact.clone());
                    facts.on_false.push(fact.clone());
                    facts.on_return.push(fact);
                }
                Outcome::Bool(true) => facts.on_true.push(fact),
                Outcome::Bool(false) => facts.on_false.push(fact),
            }
        }
        let negated = contracts
            .negated_slot()
            .and_then(|slot| slots.iter().position(|candidate| *candidate == slot))
            .and_then(|index| arguments[index].value.as_ref())
            .map(expression_span)
            .filter(|range| range != span);
        self.refinement_calls.push(RefinementCall {
            span: span.clone(),
            facts,
            negated,
        });
    }

    pub(super) fn resolve_conditional(
        &mut self,
        expression: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> (Option<Type>, Vec<Refinement>) {
        let Expr::If {
            condition,
            pattern,
            then_branch,
            else_branch,
            ..
        } = expression
        else {
            unreachable!("conditional resolver only accepts if expressions");
        };
        let condition_type = self.resolve_expression(condition, body, scope);
        if let Some(pattern) = pattern {
            self.resolve_binding_pattern(
                pattern,
                condition_type.as_ref(),
                super::PatternScope {
                    body,
                    scope,
                    visible: then_branch.span.start..then_branch.scope_end,
                    bindings: &mut std::collections::HashSet::new(),
                },
                super::PatternRequirement::Conditional,
            );
        } else if let Some(actual) = condition_type.as_ref()
            && differs(&Type::Builtin(Primitive::Bool), actual)
        {
            self.report(
                "nv::semantic::condition_type",
                format!("expected `Bool`, found `{actual}`"),
                expression_span(condition),
            );
        }
        let diverges = condition_type.as_ref().is_some_and(Type::is_never);
        let body = Body {
            unreachable: body.unreachable || diverges,
            ..body
        };
        let facts = if pattern.is_none() {
            self.facts_for(condition)
        } else {
            Facts::default()
        };
        let yes = with_facts(scope.refinements, &facts.on_true);
        let no = with_facts(scope.refinements, &facts.on_false);
        let left = self.resolve_block(
            then_branch,
            body,
            Scope {
                refinements: &yes,
                ..scope
            },
            expected,
        );
        let right = match else_branch {
            Some(branch) => self.resolve_block(
                branch,
                body,
                Scope {
                    refinements: &no,
                    ..scope
                },
                expected,
            ),
            None => Some(Type::Builtin(Primitive::Unit)),
        };
        if diverges {
            return (condition_type, Vec::new());
        }
        let (result, continuation) = match (left, right) {
            (Some(left), right) if left.is_never() => (right, facts.on_false),
            (left, Some(right)) if right.is_never() => (left, facts.on_true),
            (Some(left), Some(right)) if left == right => (Some(left), facts.on_return),
            (Some(left), Some(right))
                if expected.is_some_and(|ty| left.inhabits(ty) && right.inhabits(ty)) =>
            {
                (expected.cloned(), facts.on_return)
            }
            (Some(left), Some(right)) if left.inhabits(&right) || right.inhabits(&left) => {
                let joined = if left.inhabits(&right) { right } else { left };
                (Some(joined), facts.on_return)
            }
            (Some(left), Some(right)) => {
                self.report(
                    "nv::semantic::branch_type",
                    format!("branches have different types `{left}` and `{right}`"),
                    expression_span(expression),
                );
                (None, facts.on_return)
            }
            _ => (None, facts.on_return),
        };
        (result, continuation)
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::diagnostics;
    use indoc::indoc;

    #[test]
    fn the_bundled_negation_contract_swaps_both_refinements() {
        let source = indoc! {r#"
            function text(_ value: Int | String) -> String {
                if not(is<Int>(value)) { value } else { "integer" }
            }
            function number(_ value: Int | String) -> Int {
                if not(is<Int>(value)) { 0 } else { value }
            }
        "#};
        assert!(diagnostics(source).is_empty(), "{:?}", diagnostics(source));
    }

    #[test]
    fn assignment_and_escaping_lambdas_discard_narrowing_of_var() {
        let source = indoc! {r#"
            function save(_ read: function() -> Int) -> Unit {}
            function check(_ initial: Int | String) -> Unit {
                var value = initial;
                if is<Int>(value) {
                    save { value };
                    value = "updated";
                    let number: Int = value;
                };
            }
        "#};
        let diagnostics = diagnostics(source);
        let actual: Vec<_> = diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(
            actual,
            ["nv::semantic::return_type", "nv::semantic::binding_type"]
        );
    }

    #[test]
    fn a_user_predicate_does_not_imply_the_converse() {
        let source = indoc! {r#"
            struct User { name: String }
            struct Guest {}
            #[contract::implies(when: .Returned(true), condition: is<User>(visitor))]
            function member(_ visitor: User | Guest) -> Bool { is<User>(visitor) }
            function incorrect(_ visitor: User | Guest) -> String {
                if member(visitor) { "member" } else { visitor.name }
            }
        "#};
        let diagnostics = diagnostics(source);
        let actual: Vec<_> = diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(actual, ["nv::semantic::unknown_field"]);
    }
}
