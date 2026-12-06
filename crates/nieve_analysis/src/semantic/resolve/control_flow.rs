use super::{
    Body, Declaration, DefKey, Expr, Name, Primitive, Range, Reference, Scope, SemanticModel,
    SymbolKind, Text, Type, differs, expression_span,
};
use crate::ast::{JumpKind, WhileLoop};
use std::collections::HashSet;

pub(super) struct LambdaFrame<'s> {
    parent: Option<&'s Self>,
    pub(super) depth: usize,
    defer_depth: usize,
    expected: Option<&'s Type>,
    in_place: bool,
    pub(super) anchor: usize,
}

impl<'s> LambdaFrame<'s> {
    pub(super) fn new(
        parent: Option<&'s Self>,
        expected: Option<&'s Type>,
        in_place: bool,
        defer_depth: usize,
        anchor: usize,
    ) -> Self {
        Self {
            parent,
            depth: parent.map_or(1, |frame| frame.depth + 1),
            expected,
            in_place,
            defer_depth,
            anchor,
        }
    }

    pub(super) fn escapes_between(frame: Option<&'s Self>, depth: usize) -> bool {
        Self::between(frame, depth).any(|frame| !frame.in_place)
    }

    fn between(frame: Option<&'s Self>, depth: usize) -> impl Iterator<Item = &'s Self> {
        std::iter::successors(frame, |frame| frame.parent)
            .take_while(move |frame| frame.depth > depth)
    }
}

#[derive(Clone, Copy)]
pub(super) struct LoopFrame<'s> {
    parent: Option<&'s Self>,
    label: Option<(Name, DefKey)>,
    lambda_depth: usize,
    defer_depth: usize,
}

impl LoopFrame<'_> {
    fn enclosing(frame: Option<&Self>) -> impl Iterator<Item = &Self> {
        std::iter::successors(frame, |frame| frame.parent)
    }
}

impl SemanticModel {
    pub(super) fn loop_frame<'s>(&mut self, label: Option<&Text>, body: Body<'s>) -> LoopFrame<'s> {
        if let Some(label) = label
            && LoopFrame::enclosing(body.loop_frame)
                .any(|outer| outer.label.is_some_and(|(name, _)| name == label.text))
        {
            self.report(
                "nv::semantic::duplicate_loop_label",
                format!("`{}` already labels an enclosing loop", label.text),
                label.span.clone(),
            );
        }
        let label = label.map(|label| {
            let owner = body.function.body;
            let ordinal = self.declarations.iter().filter(|declaration| {
                matches!(declaration.id, DefKey::LoopLabel { owner: other, .. } if other == owner)
            }).count();
            let id = DefKey::LoopLabel { owner, ordinal };
            self.declarations.push(Declaration {
                id,
                span: label.span.clone(),
                signature: format!("loop label {}", label.text).into(),
                kind: SymbolKind::Reference,
            });
            (label.text, id)
        });
        LoopFrame {
            parent: body.loop_frame,
            label,
            lambda_depth: body.lambda.map_or(0, |lambda| lambda.depth),
            defer_depth: body.defer_depth,
        }
    }

    pub(super) fn resolve_while(
        &mut self,
        loop_: &WhileLoop,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let frame = self.loop_frame(loop_.label.as_ref(), body);
        let body = Body {
            loop_frame: Some(&frame),
            ..body
        };
        let condition = loop_
            .condition
            .as_ref()
            .and_then(|expr| self.resolve_expression(expr, body, scope));
        let facts = if let Some(pattern) = &loop_.pattern {
            self.resolve_binding_pattern(
                pattern,
                condition.as_ref(),
                super::PatternScope {
                    body,
                    scope,
                    visible: loop_.body.span.start..loop_.body.scope_end,
                    bindings: &mut HashSet::new(),
                },
                super::PatternRequirement::Conditional,
            );
            Vec::new()
        } else if let Some(expr) = &loop_.condition {
            if let Some(ty) = &condition
                && differs(&Type::Builtin(Primitive::Bool), ty)
            {
                self.report(
                    "nv::semantic::condition_type",
                    format!("expected `Bool`, found `{ty}`"),
                    expression_span(expr),
                );
            }
            self.facts_for(expr).on_true
        } else {
            Vec::new()
        };
        let refinements = super::narrowing::with_facts(scope.refinements, &facts);
        let scope = Scope {
            refinements: &refinements,
            ..scope
        };
        let body = Body {
            unreachable: body.unreachable || condition.as_ref().is_some_and(Type::is_never),
            ..body
        };
        self.resolve_block(&loop_.body, body, scope, None);
        Some(Type::Builtin(Primitive::Unit))
    }

    pub(super) fn resolve_jump(
        &mut self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let Expr::Jump {
            span,
            kind,
            label,
            value,
        } = expression
        else {
            unreachable!("jump resolver only accepts jump expressions");
        };
        match kind {
            JumpKind::Break | JumpKind::Continue => {
                self.resolve_loop_jump(*kind, label.as_ref(), span, body)
            }
            JumpKind::Return => {
                let expected = body.function.return_type.as_ref();
                if body.defer_depth != 0 {
                    self.jump_out_of_defer("return", span);
                } else if body.pure {
                    self.report(
                        "nv::semantic::return_outside_body",
                        "`return` must be inside a function or initializer body".into(),
                        span.clone(),
                    );
                } else {
                    self.cross_lambdas("return", span, body, 0);
                }
                self.jump_value(value.as_deref(), expected, span, body, scope);
            }
            JumpKind::Give => {
                if let Some(lambda) = body.lambda {
                    let can_exit = lambda.defer_depth == body.defer_depth;
                    if !can_exit {
                        self.jump_out_of_defer("give", span);
                    }
                    let actual =
                        self.jump_value(value.as_deref(), lambda.expected, span, body, scope);
                    if let Some(actual) = actual
                        && !body.unreachable
                        && can_exit
                        && !actual.is_never()
                    {
                        if lambda.expected.is_none_or(Type::contains_hole) {
                            self.lambda_gives
                                .push((lambda.anchor, actual, span.clone()));
                        }
                    }
                } else {
                    self.report(
                        "nv::semantic::give_outside_lambda",
                        "`give` must be inside a lambda".into(),
                        span.clone(),
                    );
                    if let Some(value) = value.as_deref() {
                        self.resolve_expression(value, body, scope);
                    }
                }
            }
        }
        Some(Type::Builtin(Primitive::Never))
    }

    fn resolve_loop_jump(
        &mut self,
        kind: JumpKind,
        label: Option<&Text>,
        span: &Range<usize>,
        body: Body<'_>,
    ) {
        let keyword = if kind == JumpKind::Break {
            "break"
        } else {
            "continue"
        };
        let labels = LoopFrame::enclosing(body.loop_frame)
            .filter(|frame| {
                frame.defer_depth == body.defer_depth
                    && !LambdaFrame::escapes_between(body.lambda, frame.lambda_depth)
            })
            .filter_map(|frame| frame.label.map(|(name, _)| name))
            .collect();
        self.jump_labels.push((span.start, labels));
        let frame = LoopFrame::enclosing(body.loop_frame).find(|frame| {
            label.is_none_or(|label| frame.label.is_some_and(|(name, _)| name == label.text))
        });
        let Some(frame) = frame else {
            if let Some(label) = label {
                self.report(
                    "nv::semantic::unknown_loop_label",
                    format!("no enclosing loop is labeled `{}`", label.text),
                    label.span.clone(),
                );
            } else {
                self.report(
                    if kind == JumpKind::Break {
                        "nv::semantic::break_outside_loop"
                    } else {
                        "nv::semantic::continue_outside_loop"
                    },
                    format!("`{keyword}` is not inside a loop"),
                    span.clone(),
                );
            }
            return;
        };
        if let (Some(label), Some((_, target))) = (label, frame.label) {
            self.references.push(Reference {
                span: label.span.clone(),
                target,
                kind: SymbolKind::Reference,
            });
        }
        if frame.defer_depth != body.defer_depth {
            self.jump_out_of_defer(keyword, span);
        } else {
            self.cross_lambdas(keyword, span, body, frame.lambda_depth);
        }
    }

    fn jump_out_of_defer(&mut self, keyword: &str, span: &Range<usize>) {
        self.report(
            "nv::semantic::jump_out_of_defer",
            format!("`{keyword}` cannot leave a `defer` block"),
            span.clone(),
        );
    }

    fn cross_lambdas(&mut self, keyword: &str, span: &Range<usize>, body: Body<'_>, depth: usize) {
        if LambdaFrame::escapes_between(body.lambda, depth) {
            self.report(
                "nv::semantic::jump_out_of_lambda",
                format!("`{keyword}` cannot leave a lambda without a calls-in-place guarantee"),
                span.clone(),
            );
        } else if !body.unreachable {
            for frame in LambdaFrame::between(body.lambda, depth) {
                self.crossed_lambdas.push(frame.anchor);
            }
        }
    }

    fn jump_value(
        &mut self,
        value: Option<&Expr>,
        expected: Option<&Type>,
        span: &Range<usize>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let actual = match value {
            Some(value) => self.resolve_expected(value, expected, body, scope),
            None => Some(Type::Builtin(Primitive::Unit)),
        };
        if let (Some(expected), Some(actual)) = (expected, &actual)
            && !expected.contains_hole()
            && !scope.accepts(actual, expected, body.function)
        {
            self.report(
                "nv::semantic::return_type",
                format!("expected `{expected}`, found `{actual}`"),
                value.map_or_else(|| span.clone(), expression_span),
            );
        }
        actual
    }

    pub(super) fn join_lambda_gives(
        &mut self,
        frame: &LambdaFrame<'_>,
        mut result: Option<Type>,
    ) -> Option<Type> {
        let mut gives = Vec::new();
        self.lambda_gives.retain(|(anchor, ty, span)| {
            if *anchor == frame.anchor {
                gives.push((ty.clone(), span.clone()));
                false
            } else {
                true
            }
        });
        for (given, span) in &gives {
            match result.as_ref() {
                Some(tail) if given.inhabits(tail) => {}
                Some(tail) if tail.inhabits(given) => result = Some(given.clone()),
                Some(tail) => {
                    self.report(
                        "nv::semantic::branch_type",
                        format!("lambda exits have different types `{tail}` and `{given}`"),
                        span.clone(),
                    );
                    return None;
                }
                None => return None,
            }
        }
        result
    }
}
