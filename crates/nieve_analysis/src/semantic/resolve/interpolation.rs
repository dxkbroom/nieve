//! Checking of lowered `\(...)` holes in interpolated strings.
//!
//! The syntax lowers each hole to `nv::op::interpolate(&$builder, value, label: x)` (see
//! `nieve_syntax::ast::INTERPOLATE_CALLEE`). The call resolves like any operation call; this module
//! checks the hole's shape first and words the failures in terms of interpolation.

use std::ops::Range;

use crate::{
    Code,
    ast::{Argument, Block, Expr, INTERPOLATE_CALLEE, INTERPOLATION_LOCAL, Statement},
};

use super::{Body, Primitive, Scope, SemanticModel, Type};

/// Whether a call is a lowered hole: the bundled callee with the hidden builder as receiver.
pub(super) fn is_hole(callee: Option<&Expr>, arguments: &[Argument]) -> bool {
    matches!(callee, Some(Expr::Name(name)) if name.text == INTERPOLATE_CALLEE)
        && matches!(
            arguments.first().and_then(|argument| argument.value.as_ref()),
            Some(Expr::Borrow { target, .. })
                if matches!(target.as_ref(), Expr::Name(name) if name.text.as_str().starts_with(INTERPOLATION_LOCAL))
        )
}

/// Whether a call's callee text and arguments are a lowered hole.
pub(super) fn is_hole_call(callee: &str, arguments: &[Argument]) -> bool {
    callee == INTERPOLATE_CALLEE
        && matches!(
            arguments.first().and_then(|argument| argument.value.as_ref()),
            Some(Expr::Borrow { target, .. })
                if matches!(target.as_ref(), Expr::Name(name) if name.text.as_str().starts_with(INTERPOLATION_LOCAL))
        )
}

impl SemanticModel {
    /// Records the overloads a hole could use, for completion and signature help: those that
    /// accept the builder, and whose value parameter accepts the value's type when it is known.
    pub(super) fn record_hole_signatures(
        &mut self,
        call: super::CallSite<'_>,
        scope: Scope<'_>,
        operation: &crate::semantic::operations::Candidates,
    ) {
        let value = call.argument_types.get(1).and_then(Option::as_ref);
        let functions = super::Functions {
            resolver: scope.resolver,
            specialized: &operation.specialized,
        };
        let signatures = operation
            .functions
            .iter()
            .filter_map(|&key| {
                let target = &functions[key];
                let parameter = target.parameters.get(1)?;
                if target.type_parameters.is_empty()
                    && let (Some(actual), Some(expected)) = (value, parameter.ty.as_ref())
                    && !actual.inhabits(expected)
                {
                    return None;
                }
                let mut signature = super::callable_signature("interpolate", target, None);
                signature.parameters.remove(0);
                Some(signature)
            })
            .collect();
        self.hole_signatures.push((call.span.clone(), signatures));
    }
}

/// The target path and prefix span of a lowered prefixed literal, `T "...\\(x)..."`.
pub(super) fn typed_target(block: &Block) -> Option<(&str, Range<usize>)> {
    if !block.is_interpolation() {
        return None;
    }
    let Some(Statement::Binding(binding)) = block.statements.first() else {
        return None;
    };
    let (_, path) = binding.name.as_ref()?.text.as_str().split_once('@')?;
    let Some(Expr::Call { span, .. }) = binding.value.as_ref() else {
        return None;
    };
    Some((path, span.clone()))
}

/// One decoded text part of a prefixed literal, for `InterpolationSegments`.
pub(super) struct Segment<'a> {
    pub(super) span: Range<usize>,
    /// The part as written, to map a decoded range back when the two agree.
    pub(super) raw: &'a str,
    pub(super) decoded: String,
    /// The `SegmentPosition` variant.
    pub(super) position: &'static str,
}

impl SemanticModel {
    /// Run `check_segment` on each part when `target` implements `InterpolationSegments`, and
    /// report a thrown `SegmentError` at its range. A part whose written form differs from its
    /// decoded text, because of escapes or a margin, reports on the whole part.
    pub(super) fn check_segments(
        &mut self,
        target: &Type,
        segments: &[Segment<'_>],
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        if segments.is_empty() || body.function.phase != crate::ast::CallablePhase::Runtime {
            return;
        }
        let Some(Type::Trait(role)) = scope
            .resolver
            .lang_type(super::LangItem::InterpolationSegments)
        else {
            return;
        };
        let role = role.key;
        let Some(check) = scope
            .resolver
            .trait_implementations(target)
            .into_iter()
            .find(|conformance| conformance.trait_type.key == role)
            .and_then(|conformance| {
                conformance
                    .methods
                    .into_iter()
                    .find_map(|(name, key)| (name.as_str() == "check_segment").then_some(key))
            })
        else {
            return;
        };
        let Some(Type::Enum(positions)) = scope
            .resolver
            .function(check)
            .parameters
            .get(1)
            .and_then(|parameter| parameter.ty.clone())
        else {
            return;
        };
        for segment in segments {
            let at = |kind| crate::eval::Expression {
                span: segment.span.clone(),
                kind,
            };
            let call = at(crate::eval::Kind::Extension(
                crate::eval::CompilerKind::Call {
                    target: check,
                    parameter_count: 2,
                    arguments: vec![
                        (
                            0,
                            at(crate::eval::Kind::Extension(
                                crate::eval::CompilerKind::Value(crate::eval::Value::TextLiteral(
                                    crate::eval::quote_text(&segment.decoded),
                                )),
                            )),
                        ),
                        (
                            1,
                            at(crate::eval::Kind::Extension(
                                crate::eval::CompilerKind::Variant(
                                    positions.key,
                                    super::Name::new(segment.position),
                                    Vec::new(),
                                ),
                            )),
                        ),
                    ],
                },
            ));
            let Some(Err(error)) = scope.resolver.evaluate_literal(call) else {
                continue;
            };
            let diagnostic = match error.kind {
                crate::eval::ErrorKind::ThrownRange(message, start, length) => {
                    let span = if segment.raw == segment.decoded {
                        let offset = |chars: usize| {
                            segment
                                .decoded
                                .char_indices()
                                .nth(chars)
                                .map_or(segment.decoded.len(), |(at, _)| at)
                        };
                        let from = offset(start);
                        let to = offset(start.saturating_add(length)).max(from);
                        segment.span.start + from..segment.span.start + to
                    } else {
                        segment.span.clone()
                    };
                    Code::InterpolationSegment.diagnostic(message, span)
                }
                // Other throws and limits are the check's own failures; a body the evaluator
                // cannot run yet is not the literal's fault, so it reports nothing.
                crate::eval::ErrorKind::InvalidCallable | crate::eval::ErrorKind::Unsupported => {
                    continue;
                }
                _ => super::evaluation::diagnostic(error),
            };
            self.diagnostics.push(diagnostic);
        }
    }

    /// Check that the prefix of `T "...\\(x)..."` implements `FromInterpolation` before the
    /// lowered `T::begin` ... `T::finish` block resolves, so a missing impl is one diagnostic.
    pub(super) fn resolve_interpolation_target(
        &mut self,
        expression: &Expr,
        block: &Block,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let (path, prefix) = typed_target(block)?;
        let path = path.to_owned();
        let name = super::normalize(&path);
        let target = scope.resolver.type_named(&name).cloned().or_else(|| {
            let info = scope
                .resolver
                .builtin_alias(&name)
                .or_else(|| self.core.info(&name))?;
            Some(if info.parameters.is_empty() {
                Type::Builtin(info.primitive)
            } else {
                Type::Applied(
                    info.primitive,
                    vec![Type::Hole; info.parameters.len()].into(),
                )
            })
        });
        let Some(target) = target else {
            self.report(Code::UnknownType, format!("unknown type `{path}`"), prefix);
            return None;
        };
        let conforms = match scope.resolver.lang_type(super::LangItem::FromInterpolation) {
            Some(Type::Trait(role)) => {
                let key = role.key;
                scope
                    .resolver
                    .trait_implementations(&target)
                    .iter()
                    .any(|conformance| conformance.trait_type.key == key)
            }
            _ => false,
        };
        if !conforms {
            self.report(
                Code::InterpolationTarget,
                format!(
                    "`{path}` cannot be built from an interpolated literal; implement `FromInterpolation` for `{path}` (literal callables run at compile time and cannot take `\\(...)`)"
                ),
                prefix,
            );
            return None;
        }
        let parts: Vec<_> = block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Expression {
                    value: Some(Expr::Call { arguments, .. }),
                    ..
                } => match arguments
                    .first()
                    .and_then(|argument| argument.value.as_ref())
                {
                    Some(Expr::InterpolationText {
                        span,
                        literal,
                        holes,
                        index,
                        ..
                    }) => Some((span.clone(), literal, holes, *index)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if let Some((_, literal, holes, _)) = parts.first()
            && let Ok(decoded) =
                crate::semantic::literals::interpolation_parts(&literal.text, holes)
        {
            let count = holes.len();
            let segments = parts
                .iter()
                .map(|(span, literal, _, index)| {
                    let position = match *index {
                        _ if count == 0 => "Only",
                        0 => "First",
                        index if index == count => "Last",
                        _ => "Between",
                    };
                    let raw = span
                        .start
                        .checked_sub(literal.span.start)
                        .and_then(|start| literal.text.get(start..start + span.len()))
                        .unwrap_or_default();
                    Segment {
                        span: span.clone(),
                        raw,
                        decoded: decoded.get(*index).cloned().unwrap_or_default(),
                        position,
                    }
                })
                .collect::<Vec<_>>();
            self.check_segments(&target, &segments, body, scope);
        }
        let span = block.span.clone();
        let outer = self.hooked_expression.replace(span);
        let result = self.resolve_expression_type(expression, expected, body, scope);
        self.hooked_expression = outer;
        result
    }

    pub(super) fn resolve_interpolation_hole(
        &mut self,
        expression: &Expr,
        span: &Range<usize>,
        arguments: &[Argument],
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let Some(value) = arguments.get(1) else {
            self.report(
                Code::SyntaxInterpolationEmpty,
                "an interpolation needs a value, as in `\\(value)`".into(),
                span.clone(),
            );
            return Some(Type::Builtin(Primitive::Unit));
        };
        if let Some(label) = &value.label {
            self.report(
                Code::SyntaxInterpolationValue,
                format!(
                    "the value of an interpolation comes first and has no label; `{}:` belongs after it",
                    label.text
                ),
                value.span.clone(),
            );
            return Some(Type::Builtin(Primitive::Unit));
        }
        if let Some(extra) = arguments[2..]
            .iter()
            .find(|argument| argument.label.is_none())
        {
            self.report(
                Code::ArgumentLabel,
                "an interpolation takes one value; label the other arguments, as in `width: 4`"
                    .into(),
                extra.span.clone(),
            );
            return Some(Type::Builtin(Primitive::Unit));
        }
        let first = self.diagnostics.len();
        let outer = self.hooked_expression.replace(span.clone());
        let result = self.resolve_expression_type(expression, expected, body, scope);
        self.hooked_expression = outer;
        let opener = span.start..(span.start + 2).min(span.end);
        let lone = matches!(
            arguments.first().and_then(|argument| argument.value.as_ref()),
            Some(Expr::Borrow { target, .. })
                if matches!(target.as_ref(), Expr::Name(name) if name.text.as_str().ends_with('~'))
        );
        if lone
            && arguments.len() == 2
            && self.diagnostics.len() == first
            && self.calls.iter().rev().any(|call| {
                call.span == opener
                    && call
                        .parameters
                        .get(1)
                        .is_some_and(|parameter| parameter.ends_with(": String"))
            })
        {
            self.report(
                Code::RedundantInterpolation,
                "interpolating a `String` alone copies it; use the value".into(),
                span.clone(),
            );
            // `"\(s)"` becomes `s`: drop the quote and `\(` before the value and `)"` after it.
            if let Some(value) = arguments[1].value.as_ref()
                && let Some(diagnostic) = self.diagnostics.last().cloned()
            {
                let value = super::expression_span(value);
                self.call_fixes.push(super::super::model::CallFix {
                    diagnostic,
                    label: "the value itself".into(),
                    edits: vec![
                        (span.start.saturating_sub(1)..value.start, String::new()),
                        (value.end..span.end + 1, String::new()),
                    ],
                });
            }
        }
        let target = match arguments
            .first()
            .and_then(|argument| argument.value.as_ref())
        {
            Some(Expr::Borrow { target, .. }) => match target.as_ref() {
                Expr::Name(name) => name
                    .text
                    .as_str()
                    .split_once('@')
                    .map_or("String", |(_, path)| path)
                    .to_owned(),
                _ => "String".to_owned(),
            },
            _ => "String".to_owned(),
        };
        let labels: Vec<_> = arguments[2..]
            .iter()
            .filter_map(|argument| argument.label.as_ref())
            .collect();
        let accepted: Vec<_> = self
            .hole_signatures
            .iter()
            .filter(|(hole, _)| *hole == *span || *hole == opener)
            .flat_map(|(_, signatures)| signatures.iter().cloned())
            .collect();
        for diagnostic in &mut self.diagnostics[first..] {
            if diagnostic.span != *span && diagnostic.span != opener {
                continue;
            }
            if diagnostic.code == Code::TraitBound.as_str()
                && diagnostic.message.contains("Display")
            {
                let shown = diagnostic
                    .message
                    .split('`')
                    .nth(1)
                    .unwrap_or("this value")
                    .to_owned();
                *diagnostic = Code::NotInterpolatable.diagnostic(
                    format!(
                        "`{shown}` cannot be interpolated into `{target}`; implement `Display` for `{shown}`, or write `\\(debug(value))`"
                    ),
                    span.clone(),
                );
            } else if diagnostic.code == Code::NoMatch.as_str() {
                // No overload takes this call. Name a written label that the value's type does
                // not take; without labels, the value has no overload at all.
                let accepted: Vec<&str> = accepted
                    .iter()
                    .flat_map(|signature| &signature.parameters)
                    .filter_map(|parameter| parameter.label.as_ref().map(|label| label.as_str()))
                    .collect();
                let unknown = labels
                    .iter()
                    .find(|label| !accepted.contains(&label.text.as_str()));
                *diagnostic = match (unknown, labels.first()) {
                    (Some(label), _) => {
                        let suggestion = closest(label.text.as_str(), &accepted)
                            .map(|known| format!(", try `{known}`"))
                            .unwrap_or_default();
                        Code::ArgumentLabel.diagnostic(
                            format!("no interpolation of this value takes `{}`{suggestion}", label.text),
                            label.span.clone(),
                        )
                    }
                    (None, Some(label)) => Code::ArgumentLabel.diagnostic(
                        format!(
                            "no interpolation of this value takes `{}` together with the other labels",
                            label.text
                        ),
                        label.span.clone(),
                    ),
                    (None, None) => Code::NotInterpolatable.diagnostic(
                        format!("this value cannot be interpolated into `{target}`; implement `Display` for its type, or write `\\(debug(value))`"),
                        span.clone(),
                    ),
                };
            }
        }
        self.debug_fixes(first, arguments);
        result
    }

    /// Offers `\(debug(value))` for each `not_interpolatable` diagnostic of this hole.
    fn debug_fixes(&mut self, first: usize, arguments: &[Argument]) {
        let Some(value) = arguments
            .get(1)
            .and_then(|argument| argument.value.as_ref())
        else {
            return;
        };
        let value = super::expression_span(value);
        let fixes: Vec<_> = self.diagnostics[first..]
            .iter()
            .filter(|diagnostic| diagnostic.code == Code::NotInterpolatable.as_str())
            .map(|diagnostic| super::super::model::CallFix {
                diagnostic: diagnostic.clone(),
                label: "`debug(...)`".into(),
                edits: vec![
                    (value.start..value.start, "debug(".into()),
                    (value.end..value.end, ")".into()),
                ],
            })
            .collect();
        self.call_fixes.extend(fixes);
    }
}

impl SemanticModel {
    /// Resolve `concat(concat(a, b), c)` and suggest one interpolated literal when the operands
    /// are strings. Only the outermost call of a chain reports.
    pub(super) fn resolve_concat_chain(
        &mut self,
        expression: &Expr,
        span: &Range<usize>,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let reported = self.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == Code::ConcatChain.as_str()
                && diagnostic.span.start <= span.start
                && span.end <= diagnostic.span.end
        });
        let outer = self.hooked_expression.replace(span.clone());
        let result = self.resolve_expression_type(expression, expected, body, scope);
        self.hooked_expression = outer;
        if !reported && result == Some(Type::Builtin(Primitive::String)) {
            self.report(
                Code::ConcatChain,
                "a chain of `concat` calls on strings reads better as one interpolated literal, `\"\\(a)\\(b)\\(c)\"`".into(),
                span.clone(),
            );
        }
        result
    }
}

/// The number of operands of a nested `concat` call chain, or 0 for any other expression.
pub(super) fn concat_operands(expression: &Expr) -> usize {
    match expression {
        Expr::Call {
            callee: Some(callee),
            arguments,
            ..
        } if matches!(callee.as_ref(), Expr::Name(name)
            if name.text == "concat" || name.text.as_str().ends_with("::concat"))
            && arguments.len() == 2
            && arguments.iter().all(|argument| argument.label.is_none()) =>
        {
            arguments
                .iter()
                .map(|argument| {
                    argument
                        .value
                        .as_ref()
                        .map_or(1, |value| concat_operands(value).max(1))
                })
                .sum()
        }
        _ => 0,
    }
}

fn closest<'a>(label: &str, known: &[&'a str]) -> Option<&'a str> {
    known
        .iter()
        .copied()
        .map(|known| (distance(label, known), known))
        .filter(|(distance, _)| *distance <= 2)
        .min()
        .map(|(_, known)| known)
}

fn distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, b) in right.iter().enumerate() {
            let cost = usize::from(a != *b);
            current.push(
                (previous[j] + cost)
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    previous[right.len()]
}
