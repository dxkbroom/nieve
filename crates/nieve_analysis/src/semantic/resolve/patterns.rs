use super::{
    Body, CallSite, DefKey, Name, Primitive, Range, Reference, Scope, SemanticModel, SymbolKind,
    Text, Type, differs, expression_span, normalize, records,
};
use crate::ast::{Argument, Expr, MatchArm, Pattern, PatternArgument, PatternKind};
use std::collections::HashSet;

struct PatternScope<'s> {
    body: Body<'s>,
    scope: Scope<'s>,
    visible: Range<usize>,
    bindings: HashSet<Name>,
}

struct PatternField {
    name: Option<Name>,
    ty: Option<Type>,
    definition: Option<DefKey>,
}

impl SemanticModel {
    pub(super) fn resolve_match(
        &mut self,
        span: &Range<usize>,
        scrutinee: &Expr,
        arms: &[MatchArm],
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let input = self.resolve_expression(scrutinee, body, scope);
        let body = Body {
            unreachable: body.unreachable || input.as_ref().is_some_and(Type::is_never),
            ..body
        };
        let mut result = Some(Type::Builtin(Primitive::Never));
        for arm in arms {
            if let Some(pattern) = &arm.pattern {
                let start = arm
                    .value
                    .as_ref()
                    .map_or(pattern.span.end, |value| expression_span(value).start);
                let mut context = PatternScope {
                    body,
                    scope,
                    visible: start..arm.span.end,
                    bindings: HashSet::new(),
                };
                self.resolve_pattern(pattern, input.as_ref(), &mut context);
            }
            let value = arm
                .value
                .as_ref()
                .and_then(|value| self.resolve_expected(value, expected, body, scope));
            result = match (result, value) {
                (Some(earlier), next) if earlier.is_never() => next,
                (previous, Some(next)) if next.is_never() => previous,
                (Some(earlier), Some(next)) if earlier == next => Some(earlier),
                (Some(earlier), Some(next)) => {
                    if !input.as_ref().is_some_and(Type::is_never) {
                        self.report(
                            "nv::semantic::branch_type",
                            format!("arms have different types `{earlier}` and `{next}`"),
                            span.clone(),
                        );
                    }
                    None
                }
                _ => None,
            };
        }
        if input.as_ref().is_some_and(Type::is_never) {
            input
        } else {
            result
        }
    }

    fn resolve_pattern(
        &mut self,
        pattern: &Pattern,
        expected: Option<&Type>,
        context: &mut PatternScope<'_>,
    ) {
        match &pattern.kind {
            PatternKind::Wildcard => {}
            PatternKind::Bind(name) => self.bind_pattern_name(name, expected, context),
            PatternKind::Unit => {
                self.check_pattern_type(
                    expected,
                    Some(&Type::Builtin(Primitive::Unit)),
                    &pattern.span,
                );
            }
            PatternKind::Boolean(_) => {
                self.check_pattern_type(
                    expected,
                    Some(&Type::Builtin(Primitive::Bool)),
                    &pattern.span,
                );
            }
            PatternKind::Integer(value) => {
                let ty = self.number(self.core.literal_defaults.0, value, false);
                self.check_pattern_type(expected, ty.as_ref(), &value.span);
            }
            PatternKind::String(value) => {
                let ty = self.string(value);
                self.check_pattern_type(expected, ty.as_ref(), &value.span);
            }
            PatternKind::Path(name) => {
                let path = normalize(name.text.as_str());
                if let Some((owner, _)) = path.rsplit_once("::")
                    && matches!(
                        context.scope.resolver.type_named(owner),
                        Some(Type::Enum(_))
                    )
                {
                    self.resolve_constructor_pattern(name, false, None, false, expected, context);
                } else {
                    self.resolve_value_pattern(name, expected, context);
                }
            }
            PatternKind::Constructor {
                name,
                shorthand,
                arguments,
                rest,
            } => {
                self.resolve_constructor_pattern(
                    name,
                    *shorthand,
                    arguments.as_deref(),
                    *rest,
                    expected,
                    context,
                );
            }
        }
        if let Some(alias) = &pattern.alias {
            self.bind_pattern_name(alias, expected, context);
        }
    }

    fn check_pattern_type(
        &mut self,
        expected: Option<&Type>,
        actual: Option<&Type>,
        span: &Range<usize>,
    ) {
        if let (Some(expected), Some(actual)) = (expected, actual)
            && !expected.is_never()
            && differs(expected, actual)
        {
            self.report(
                "nv::semantic::pattern_type",
                format!("expected a pattern for `{expected}`, found `{actual}`"),
                span.clone(),
            );
        }
    }

    fn bind_pattern_name(
        &mut self,
        name: &Text,
        ty: Option<&Type>,
        context: &mut PatternScope<'_>,
    ) {
        if !context.bindings.insert(name.text) {
            self.report(
                "nv::semantic::duplicate_binding",
                format!("pattern already binds `{}`", name.text),
                name.span.clone(),
            );
            return;
        }
        let start = name.span.start;
        if self
            .visible_locals(start)
            .any(|local| local.name == name.text)
            || context.body.function.bindings.contains_key(&name.text)
            || context.scope.resolver.constant(name.text).is_some()
            || context.scope.resolver.name(name.text).is_some()
            || context
                .scope
                .resolver
                .operation(name.text.as_str())
                .is_some()
            || context
                .scope
                .resolver
                .type_named(name.text.as_str())
                .is_some()
        {
            self.report(
                "nv::semantic::pattern_shadows",
                format!(
                    "pattern binding `{}` shadows a name already in scope",
                    name.text
                ),
                name.span.clone(),
            );
        }
        self.declare_scoped_binding(
            name.clone(),
            ty.cloned(),
            context.visible.clone(),
            context.body,
        );
    }

    fn resolve_value_pattern(
        &mut self,
        name: &Text,
        expected: Option<&Type>,
        context: &PatternScope<'_>,
    ) {
        let Some((target, actual)) = context.scope.resolver.pattern_constant(name.text) else {
            self.report(
                "nv::semantic::unknown_name",
                format!("unknown constant `{}` in pattern", name.text),
                name.span.clone(),
            );
            return;
        };
        self.references.push(Reference {
            span: name.span.clone(),
            target: *target,
            kind: SymbolKind::Constant,
        });
        self.check_pattern_type(expected, actual.as_ref(), &name.span);
        let (Some(expected), Some(actual)) = (expected, actual.as_ref()) else {
            return;
        };
        if expected.is_never() || differs(expected, actual) {
            return;
        }

        let callee = Text {
            text: Name::new("nv::op::equals"),
            span: name.span.start..name.span.start,
        };
        let Some(operation) = context
            .scope
            .operation(callee.text.as_str(), Some(expected))
        else {
            return;
        };
        if operation.functions.is_empty() {
            self.report(
                "nv::semantic::no_match",
                format!("no visible overload of `equals` accepts `{expected}`"),
                name.span.clone(),
            );
            return;
        }
        let arguments = std::array::from_fn::<_, 2, _>(|_| Argument {
            span: name.span.clone(),
            label: None,
            value: None,
        });
        let result = self.resolve_candidates(
            CallSite {
                callee: &callee,
                span: &name.span,
                arguments: &arguments,
                argument_types: &[Some(expected.clone()), Some(actual.clone())],
                contextual: false,
                explicit_types: None,
            },
            context.body,
            context.scope,
            &operation.functions,
            false,
            Some(&operation),
        );
        self.check_pattern_type(
            Some(&Type::Builtin(Primitive::Bool)),
            result.as_ref(),
            &name.span,
        );
    }

    fn resolve_constructor_pattern(
        &mut self,
        name: &Text,
        shorthand: bool,
        arguments: Option<&[PatternArgument]>,
        rest: bool,
        expected: Option<&Type>,
        context: &mut PatternScope<'_>,
    ) {
        let path = normalize(name.text.as_str());
        if !shorthand && let Some(Type::Struct(key)) = context.scope.resolver.type_named(&path) {
            self.check_pattern_type(expected, Some(&Type::Struct(*key)), &name.span);
            self.references.push(Reference {
                span: name.span.clone(),
                target: DefKey::Item(*key),
                kind: SymbolKind::Struct,
            });
            let builder = context.scope.resolver.function(super::BodyKey::Item(*key));
            let fields: Vec<_> = builder
                .parameters
                .iter()
                .enumerate()
                .map(|(index, field)| PatternField {
                    name: field.label,
                    ty: field.ty.clone(),
                    definition: Some(DefKey::Field { owner: *key, index }),
                })
                .collect();
            self.resolve_pattern_fields(
                name,
                arguments.unwrap_or_default(),
                rest,
                &fields,
                context,
            );
            return;
        }
        let enum_variant = if shorthand {
            match expected {
                Some(Type::Enum(ty)) => Some((ty, path.as_str())),
                _ => None,
            }
        } else {
            path.rsplit_once("::").and_then(|(owner, variant)| {
                match context.scope.resolver.type_named(owner) {
                    Some(Type::Enum(ty)) => Some((ty, variant)),
                    _ => None,
                }
            })
        };
        let Some((enumeration, variant_name)) = enum_variant else {
            if !shorthand || expected.is_some_and(|ty| !ty.is_never()) {
                self.report(
                    if shorthand {
                        "nv::semantic::cannot_infer_variant"
                    } else {
                        "nv::semantic::unknown_type"
                    },
                    format!("cannot resolve constructor pattern `{}`", name.text),
                    name.span.clone(),
                );
            }
            self.recover_pattern_fields(arguments, context);
            return;
        };
        if let Some(Type::Enum(report)) = context.scope.resolver.type_named("nv::outcome::Report")
            && report.key == enumeration.key
        {
            self.report(
                "nv::semantic::opaque_pattern",
                "`Report` cannot be destructured; bind it and call `report.error()`".into(),
                name.span.clone(),
            );
            self.recover_pattern_fields(arguments, context);
            return;
        }
        let Some(shape) = context.scope.resolver.enum_shape(enumeration.key) else {
            return;
        };
        let Some(variant) = shape.variants.iter().find(|variant| {
            variant
                .name
                .is_some_and(|name| name.as_str() == variant_name)
        }) else {
            self.report(
                "nv::semantic::unknown_variant",
                format!("unknown variant `{variant_name}`"),
                name.span.clone(),
            );
            self.recover_pattern_fields(arguments, context);
            return;
        };
        self.references.push(Reference {
            span: name.span.clone(),
            target: DefKey::Item(enumeration.key),
            kind: SymbolKind::Enum,
        });
        let instantiated = match expected {
            Some(Type::Enum(ty)) if ty.key == enumeration.key => ty,
            _ => enumeration,
        };
        let actual = Type::Enum(instantiated.clone());
        self.check_pattern_type(expected, Some(&actual), &name.span);
        let substitutions: Vec<_> = instantiated.arguments.iter().cloned().map(Some).collect();
        let substitute =
            |ty: &Option<Type>| ty.as_ref().and_then(|ty| ty.substitute(&substitutions));
        match &variant.payload {
            records::VariantShapePayload::Unit if arguments.is_none() => {}
            records::VariantShapePayload::Unit => {
                self.report(
                    "nv::semantic::argument_count",
                    format!("unit variant `{variant_name}` has no payload"),
                    name.span.clone(),
                );
                self.recover_pattern_fields(arguments, context);
            }
            records::VariantShapePayload::Positional(payload) => {
                let arguments = arguments.unwrap_or_default();
                match arguments {
                    [] if rest => {}
                    [argument] if argument.label.is_none() => {
                        let ty = substitute(payload);
                        if let Some(pattern) = &argument.pattern {
                            self.resolve_pattern(pattern, ty.as_ref(), context);
                        }
                    }
                    [argument] => {
                        self.report(
                            "nv::semantic::argument_label",
                            format!("variant `{variant_name}` has an unlabeled payload"),
                            argument.span.clone(),
                        );
                        self.recover_pattern_fields(Some(arguments), context);
                    }
                    _ => {
                        self.report(
                            "nv::semantic::argument_count",
                            format!("variant `{variant_name}` takes one payload pattern"),
                            name.span.clone(),
                        );
                        self.recover_pattern_fields(Some(arguments), context);
                    }
                }
            }
            records::VariantShapePayload::Named(fields) => {
                let fields: Vec<_> = fields
                    .iter()
                    .map(|(name, ty)| PatternField {
                        name: *name,
                        ty: substitute(ty),
                        definition: None,
                    })
                    .collect();
                self.resolve_pattern_fields(
                    name,
                    arguments.unwrap_or_default(),
                    rest,
                    &fields,
                    context,
                );
            }
        }
    }

    fn resolve_pattern_fields(
        &mut self,
        name: &Text,
        arguments: &[PatternArgument],
        rest: bool,
        fields: &[PatternField],
        context: &mut PatternScope<'_>,
    ) {
        let mut seen = vec![false; fields.len()];
        let mut next = 0;
        let mut invalid = false;
        for argument in arguments {
            let resolved = argument.label.as_ref().and_then(|label| {
                let Some(index) = fields
                    .iter()
                    .position(|field| field.name == Some(label.text))
                else {
                    self.report(
                        "nv::semantic::unknown_field",
                        format!("`{}` has no field `{}`", name.text, label.text),
                        label.span.clone(),
                    );
                    return None;
                };
                if index < next {
                    self.report(
                        "nv::semantic::argument_label",
                        "pattern fields must appear once in declaration order".into(),
                        label.span.clone(),
                    );
                    return None;
                }
                seen[index] = true;
                next = index + 1;
                if let Some(target) = fields[index].definition {
                    self.references.push(Reference {
                        span: label.span.clone(),
                        target,
                        kind: SymbolKind::Field,
                    });
                }
                Some(&fields[index])
            });
            if argument.label.is_none() {
                self.report(
                    "nv::semantic::argument_label",
                    format!("fields of `{}` require labels in patterns", name.text),
                    argument.span.clone(),
                );
            }
            invalid |= resolved.is_none();
            if let Some(pattern) = &argument.pattern {
                self.resolve_pattern(
                    pattern,
                    resolved.and_then(|field| field.ty.as_ref()),
                    context,
                );
            }
        }
        if !rest && !invalid {
            let missing: Vec<_> = fields
                .iter()
                .zip(seen)
                .filter_map(|(field, seen)| (!seen).then_some(field.name).flatten())
                .map(|name| format!("`{name}`"))
                .collect();
            if !missing.is_empty() {
                self.report(
                    "nv::semantic::missing_field",
                    format!(
                        "pattern for `{}` does not mention {}; write `..` to ignore the remaining fields",
                        name.text, missing.join(", "),
                    ),
                    name.span.clone(),
                );
            }
        }
    }

    fn recover_pattern_fields(
        &mut self,
        arguments: Option<&[PatternArgument]>,
        context: &mut PatternScope<'_>,
    ) {
        for pattern in arguments
            .unwrap_or_default()
            .iter()
            .filter_map(|argument| argument.pattern.as_ref())
        {
            self.resolve_pattern(pattern, None, context);
        }
    }
}
