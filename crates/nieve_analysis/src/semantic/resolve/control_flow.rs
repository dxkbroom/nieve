use super::{
    Body, Expr, Name, Primitive, Range, Scope, SemanticModel, Text, Type, differs, expression_span,
};
use crate::ast::{JumpKind, WhileLoop};
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(super) struct LoopFrame<'s> {
    parent: Option<&'s Self>,
    label: Option<Name>,
    lambda_depth: usize,
}

impl LoopFrame<'_> {
    fn enclosing(frame: Option<&Self>) -> impl Iterator<Item = &Self> {
        std::iter::successors(frame, |frame| frame.parent)
    }
}

impl SemanticModel {
    pub(super) fn resolve_while(
        &mut self,
        loop_: &WhileLoop,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let label = loop_.label.as_ref().map(|label| label.text);
        if let Some(label) = &loop_.label
            && LoopFrame::enclosing(body.loop_frame).any(|outer| outer.label == Some(label.text))
        {
            self.report(
                "nv::semantic::duplicate_loop_label",
                format!("`{}` already labels an enclosing loop", label.text),
                label.span.clone(),
            );
        }
        let frame = LoopFrame {
            parent: body.loop_frame,
            label,
            lambda_depth: body.lambda_depth,
        };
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
                false,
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
                if body.pure {
                    self.report(
                        "nv::semantic::return_outside_body",
                        "`return` must be inside a function or initializer body".into(),
                        span.clone(),
                    );
                } else if body.lambda_depth != 0 {
                    self.jump_out_of_lambda("return", span);
                }
                let actual = match value.as_deref() {
                    Some(value) => self.resolve_expected(value, expected, body, scope),
                    None => Some(Type::Builtin(Primitive::Unit)),
                };
                if let (Some(expected), Some(actual)) = (expected, actual)
                    && differs(expected, &actual)
                {
                    self.report(
                        "nv::semantic::return_type",
                        format!("expected `{expected}`, found `{actual}`"),
                        value
                            .as_deref()
                            .map_or_else(|| span.clone(), expression_span),
                    );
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
        let frame = LoopFrame::enclosing(body.loop_frame)
            .find(|frame| label.is_none_or(|label| frame.label == Some(label.text)));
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
        if frame.lambda_depth != body.lambda_depth {
            self.jump_out_of_lambda(keyword, span);
        }
    }

    fn jump_out_of_lambda(&mut self, keyword: &str, span: &Range<usize>) {
        self.report(
            "nv::semantic::jump_out_of_lambda",
            format!("`{keyword}` cannot leave this lambda"),
            span.clone(),
        );
    }
}
