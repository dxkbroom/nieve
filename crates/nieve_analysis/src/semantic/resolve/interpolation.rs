//! Checking of lowered `\(...)` holes in interpolated strings.
//!
//! The syntax lowers each hole to `nv::op::interpolate(&$builder, value, label: x)` (see
//! `nieve_syntax::ast::INTERPOLATE_CALLEE`). The call resolves like any operation call; this module
//! checks the hole's shape first and words the failures in terms of interpolation.

use std::ops::Range;

use crate::{
    Code,
    ast::{Argument, Expr, INTERPOLATE_CALLEE, INTERPOLATION_LOCAL},
};

use super::{Body, Primitive, Scope, SemanticModel, Type};

/// The labels of the bundled overloads, for did-you-mean suggestions.
const BUNDLED_LABELS: &[&str] = &[
    "align", "fill", "places", "prefix", "radix", "sign", "width",
];

/// Whether a call is a lowered hole: the bundled callee with the hidden builder as receiver.
pub(super) fn is_hole(callee: Option<&Expr>, arguments: &[Argument]) -> bool {
    matches!(callee, Some(Expr::Name(name)) if name.text == INTERPOLATE_CALLEE)
        && matches!(
            arguments.first().and_then(|argument| argument.value.as_ref()),
            Some(Expr::Borrow { target, .. })
                if matches!(target.as_ref(), Expr::Name(name) if name.text.as_str().starts_with(INTERPOLATION_LOCAL))
        )
}

impl SemanticModel {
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
        }
        let labels: Vec<_> = arguments[2..]
            .iter()
            .filter_map(|argument| argument.label.as_ref())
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
                        "`{shown}` cannot be interpolated into `String`; implement `Display` for `{shown}`, or write `\\(debug(value))`"
                    ),
                    span.clone(),
                );
            } else if diagnostic.code == Code::NoMatch.as_str()
                || diagnostic.code == Code::AmbiguousCall.as_str() && labels.is_empty()
            {
                let unknown = labels
                    .iter()
                    .find(|label| !BUNDLED_LABELS.contains(&label.text.as_str()));
                *diagnostic = match unknown {
                    Some(label) => {
                        let suggestion = closest(label.text.as_str())
                            .map(|known| format!(", try `{known}`"))
                            .unwrap_or_default();
                        Code::ArgumentLabel.diagnostic(
                            format!("no interpolation of this value takes `{}`{suggestion}", label.text),
                            label.span.clone(),
                        )
                    }
                    None => Code::NotInterpolatable.diagnostic(
                        "this value cannot be interpolated into `String` with these labels; implement `Display` for its type, or write `\\(debug(value))`".to_owned(),
                        span.clone(),
                    ),
                };
            }
        }
        result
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

fn closest(label: &str) -> Option<&'static str> {
    BUNDLED_LABELS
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
