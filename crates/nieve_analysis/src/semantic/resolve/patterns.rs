mod coverage;

use super::{
    Body, CallKind, CallSite, DefKey, Name, Primitive, Range, Reference, Scope, SemanticModel,
    SymbolKind, Text, Type, differs, expression_span, normalize, records,
};
use crate::Code;
use crate::ast::{Argument, Expr, MatchArm, Pattern, PatternArgument, PatternKind};
use crate::semantic::{
    LangItem,
    literals::{integer_value, string_value},
    model::{MatchPattern, MatchPatterns},
};
use coverage::{CheckedPattern, Constructor, Coverage};
use std::collections::HashSet;

pub(super) struct PatternScope<'s, 'b> {
    pub(super) body: Body<'s>,
    pub(super) scope: Scope<'s>,
    pub(super) visible: Range<usize>,
    pub(super) bindings: &'b mut HashSet<Name>,
}

#[derive(Clone, Copy)]
pub(super) enum PatternRequirement {
    Conditional,
    Binding,
    Iteration,
}

struct ConstructorInput<'a> {
    name: &'a Text,
    dot: Option<usize>,
    arguments: Option<&'a [PatternArgument]>,
    arguments_start: Option<usize>,
    rest: bool,
}

struct PatternField {
    name: Option<Name>,
    ty: Option<Type>,
    definition: Option<DefKey>,
}

fn match_candidates(coverage: &Coverage<'_>, input: &Type) -> Vec<(CheckedPattern, MatchPattern)> {
    let mut constructors = Vec::new();
    for member in input.members() {
        for (constructor, fields) in coverage.constructors(Some(member)).into_iter().flatten() {
            if !constructors.iter().any(|(seen, _)| *seen == constructor) {
                constructors.push((constructor, fields.len()));
            }
        }
    }
    let mut patterns = Vec::new();
    for (constructor, size) in &constructors {
        let pattern = CheckedPattern::Case(constructor.clone(), vec![CheckedPattern::Any; *size]);
        let mut signature = coverage.describe(&pattern);
        let (name, kind, variant) = match constructor {
            Constructor::Variant(key, variant) => {
                let ambiguous = constructors.iter().filter(|(other, _)| matches!(other, Constructor::Variant(_, name) if name == variant)).count() > 1;
                if ambiguous {
                    if !matches!(coverage.scope.resolver.type_named(key.name.as_str()), Some(Type::Enum(ty)) if ty.key == *key)
                    {
                        continue;
                    }
                    signature = format!("{}::{}", key.name, &signature[1..]);
                    (
                        format!("{}::{variant}", key.name),
                        SymbolKind::Enum,
                        Some(*variant),
                    )
                } else {
                    (format!(".{variant}"), SymbolKind::Enum, Some(*variant))
                }
            }
            Constructor::Struct(key) => (key.name.to_string(), SymbolKind::Struct, None),
            _ => (signature.clone(), SymbolKind::Keyword, None),
        };
        patterns.push((
            pattern,
            MatchPattern {
                name,
                signature,
                kind,
                variant,
            },
        ));
    }
    patterns.push((
        CheckedPattern::Any,
        MatchPattern {
            name: "_".into(),
            signature: "_".into(),
            kind: SymbolKind::Keyword,
            variant: None,
        },
    ));
    patterns
}

fn useful_patterns(
    coverage: &Coverage<'_>,
    covered: &[CheckedPattern],
    candidates: &[(CheckedPattern, MatchPattern)],
    input: &Type,
) -> Vec<MatchPattern> {
    candidates
        .iter()
        .filter(|(pattern, _)| coverage.witness(covered, pattern, input).is_some())
        .map(|(_, completion)| completion.clone())
        .collect()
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
        let diverges = input.as_ref().is_some_and(Type::is_never);
        let body = Body {
            unreachable: body.unreachable || diverges,
            ..body
        };
        let coverage = Coverage {
            scope,
            boolean_type: self.core.boolean_type(),
        };
        let mut covered = Vec::new();
        let candidates = input
            .as_ref()
            .map(|ty| match_candidates(&coverage, ty))
            .unwrap_or_default();
        let mut completion = MatchPatterns {
            offset: span.start,
            slots: Vec::new(),
        };
        let mut after = expression_span(scrutinee).end;
        let mut complete_patterns = true;
        let mut result = Some(Type::Builtin(Primitive::Never));
        for arm in arms {
            if !arm.annotations.is_empty() {
                scope.resolver.check_attributes(
                    self,
                    &arm.annotations,
                    super::AttributeTarget::MatchArm,
                );
            }
            if let Some(input) = input.as_ref() {
                completion.slots.push((
                    after,
                    useful_patterns(&coverage, &covered, &candidates, input),
                ));
            }
            after = arm.span.end;

            let mut arm_body = body;
            if let Some(pattern) = &arm.pattern {
                let mut context = PatternScope {
                    body,
                    scope,
                    visible: pattern.span.end..arm.span.end,
                    bindings: &mut HashSet::new(),
                };
                let before = self.diagnostics.len();
                let effects_before = self.effects.len();
                let checked = self.resolve_pattern(pattern, input.as_ref(), &mut context);
                let valid = self.diagnostics[before..]
                    .iter()
                    .all(crate::Diagnostic::is_warning);
                complete_patterns &= valid && arm.value.is_some();
                if let Some(ty) = input
                    .as_ref()
                    .filter(|_| valid && arm.value.is_some() && !diverges)
                {
                    if coverage.witness(&covered, &checked, ty).is_none() {
                        self.report(
                            Code::UnreachablePattern,
                            "this arm is unreachable".into(),
                            pattern.span.clone(),
                        );
                        arm_body.unreachable = true;
                        self.effects.truncate(effects_before);
                    } else if arm.guard.is_none() && checked.proves_coverage() {
                        covered.push(checked);
                    }
                }
            } else {
                complete_patterns = false;
            }
            let guard = arm.guard.as_ref().and_then(|guard| {
                let ty = self.resolve_expression(guard, arm_body, scope)?;
                if differs(&Type::Builtin(Primitive::Bool), &ty) {
                    self.report(
                        Code::ConditionType,
                        format!("expected `Bool`, found `{ty}`"),
                        expression_span(guard),
                    );
                }
                Some(ty)
            });
            let guard_diverges = guard.as_ref().is_some_and(Type::is_never);
            arm_body.unreachable |= guard_diverges;
            let facts = arm
                .guard
                .as_ref()
                .map_or_else(super::narrowing::Facts::default, |guard| {
                    self.facts_for(guard)
                });
            let refinements = super::narrowing::with_facts(scope.refinements, &facts.on_true);
            let arm_scope = Scope {
                refinements: &refinements,
                ..scope
            };
            let value = arm
                .value
                .as_ref()
                .and_then(|value| self.resolve_expected(value, expected, arm_body, arm_scope));
            let value = if guard_diverges { guard } else { value };
            result = match (result, value) {
                (Some(earlier), next) if earlier.is_never() => next,
                (previous, Some(next)) if next.is_never() => previous,
                (Some(earlier), Some(next)) if earlier == next => Some(earlier),
                (Some(earlier), Some(next)) => {
                    if !input.as_ref().is_some_and(Type::is_never) {
                        self.report(
                            Code::BranchType,
                            format!("arms have different types `{earlier}` and `{next}`"),
                            span.clone(),
                        );
                    }
                    None
                }
                _ => None,
            };
        }
        if let Some(input) = input.as_ref() {
            completion.slots.push((
                after,
                useful_patterns(&coverage, &covered, &candidates, input),
            ));
            self.match_patterns.push(completion);
        }
        if let Some(ty) = input.as_ref().filter(|_| complete_patterns && !diverges) {
            let mut missing = Vec::new();
            while missing.len() < 5 {
                let Some(witness) = coverage.witness(&covered, &CheckedPattern::Any, ty) else {
                    break;
                };
                missing.push(format!("`{}`", coverage.describe(&witness)));
                covered.push(witness);
            }
            if !missing.is_empty() {
                self.report(
                    Code::NonExhaustiveMatch,
                    format!("`match` is not exhaustive; missing {}", missing.join(", ")),
                    span.clone(),
                );
            }
        }
        if diverges { input } else { result }
    }

    pub(super) fn resolve_binding_pattern(
        &mut self,
        pattern: &Pattern,
        expected: Option<&Type>,
        mut context: PatternScope<'_, '_>,
        requirement: PatternRequirement,
    ) {
        let before = self.diagnostics.len();
        let checked = self.resolve_pattern(pattern, expected, &mut context);
        if let Some(ty) = expected.filter(|_| {
            !matches!(requirement, PatternRequirement::Conditional)
                && self.diagnostics[before..]
                    .iter()
                    .all(crate::Diagnostic::is_warning)
        }) {
            let coverage = Coverage {
                scope: context.scope,
                boolean_type: self.core.boolean_type(),
            };
            let mut covered = Vec::new();
            if checked.proves_coverage() {
                covered.push(checked);
            }
            if let Some(missing) = coverage.witness(&covered, &CheckedPattern::Any, ty) {
                let help = match requirement {
                    PatternRequirement::Binding => "add `else { ... }` or use `match`",
                    _ => "match the item inside the loop to handle missing cases",
                };
                self.report(
                    Code::RefutablePattern,
                    format!(
                        "this pattern can miss `{}`; {help}",
                        coverage.describe(&missing)
                    ),
                    pattern.span.clone(),
                );
            }
        }
    }

    fn resolve_pattern(
        &mut self,
        pattern: &Pattern,
        expected: Option<&Type>,
        context: &mut PatternScope<'_, '_>,
    ) -> CheckedPattern {
        let checked = match &pattern.kind {
            PatternKind::Wildcard => CheckedPattern::Any,
            PatternKind::Bind(name) => {
                self.bind_pattern_name(name, expected, context);
                CheckedPattern::Any
            }
            PatternKind::Unit => {
                self.check_pattern_type(
                    expected,
                    Some(&Type::Builtin(Primitive::Unit)),
                    &pattern.span,
                );
                CheckedPattern::Case(Constructor::Unit, Vec::new())
            }
            PatternKind::Boolean(value) => {
                self.check_pattern_type(
                    expected,
                    Some(&Type::Builtin(Primitive::Bool)),
                    &pattern.span,
                );
                CheckedPattern::Case(Constructor::Bool(*value), Vec::new())
            }
            PatternKind::Integer(value) => {
                let ty = self.default_number(value, false, context.body, context.scope);
                self.check_pattern_type(expected, ty.as_ref(), &value.span);
                integer_value(&value.text).map_or(
                    CheckedPattern::Opaque,
                    |(negative, magnitude)| {
                        CheckedPattern::Case(
                            Constructor::Integer {
                                negative,
                                magnitude,
                            },
                            Vec::new(),
                        )
                    },
                )
            }
            PatternKind::String(value)
                if super::super::literals::has_interpolation(value.text.as_str()) =>
            {
                self.report(
                    Code::SyntaxInterpolationInPattern,
                    "a string pattern cannot interpolate; it matches fixed text only".into(),
                    value.span.clone(),
                );
                CheckedPattern::Opaque
            }
            PatternKind::String(value) => {
                let ty = self.string(value);
                self.check_pattern_type(expected, ty.as_ref(), &value.span);
                string_value(&value.text).map_or(CheckedPattern::Opaque, |value| {
                    CheckedPattern::Case(Constructor::String(value), Vec::new())
                })
            }
            PatternKind::Path(name) => {
                let path = normalize(name.text.as_str());
                if let Some((owner, _)) = path.rsplit_once("::")
                    && matches!(
                        context.scope.resolver.type_named(owner),
                        Some(Type::Enum(_))
                    )
                {
                    self.resolve_constructor_pattern(
                        ConstructorInput {
                            name,
                            dot: None,
                            arguments: None,
                            arguments_start: None,
                            rest: false,
                        },
                        expected,
                        context,
                    )
                } else {
                    self.resolve_value_pattern(name, expected, context);
                    CheckedPattern::Opaque
                }
            }
            PatternKind::Constructor {
                name,
                shorthand,
                arguments,
                arguments_span,
                arguments_open,
                rest,
            } => {
                let resolved = self.resolve_constructor_pattern(
                    ConstructorInput {
                        name,
                        dot: shorthand.then_some(pattern.span.start),
                        arguments: arguments.as_deref(),
                        arguments_start: arguments_span.as_ref().map(|span| span.start),
                        rest: *rest || *arguments_open,
                    },
                    expected,
                    context,
                );
                if *arguments_open {
                    CheckedPattern::Opaque
                } else {
                    resolved
                }
            }
        };
        if let Some(alias) = &pattern.alias {
            self.bind_pattern_name(
                alias,
                checked.member(expected, self.core.boolean_type()),
                context,
            );
        }
        checked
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
                Code::PatternType,
                format!("expected a pattern for `{expected}`, found `{actual}`"),
                span.clone(),
            );
        }
    }

    fn bind_pattern_name(
        &mut self,
        name: &Text,
        ty: Option<&Type>,
        context: &mut PatternScope<'_, '_>,
    ) {
        if !context.bindings.insert(name.text) {
            self.report(
                Code::DuplicateBinding,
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
                Code::PatternShadows,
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
        context: &PatternScope<'_, '_>,
    ) {
        let Some((target, actual)) = context.scope.resolver.pattern_constant(name.text) else {
            self.report(
                Code::UnknownName,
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

        let Some(equals) = context
            .scope
            .resolver
            .operation_role_name(super::OperationRole::Equals)
        else {
            self.report(
                Code::LangItem,
                "missing bundled lang item `equals`".into(),
                name.span.clone(),
            );
            return;
        };
        let callee = Text {
            text: equals,
            span: name.span.start..name.span.start,
        };
        let Some(operation) =
            context
                .scope
                .operation(callee.text.as_str(), Some(expected), context.body.function)
        else {
            return;
        };
        if operation.functions.is_empty() {
            self.report(
                Code::NoMatch,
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
            CallKind::Operation(&operation),
            &operation.specialized,
        );
        self.check_pattern_type(
            Some(&Type::Builtin(Primitive::Bool)),
            result.as_ref(),
            &name.span,
        );
    }

    fn resolve_constructor_pattern(
        &mut self,
        input: ConstructorInput<'_>,
        expected: Option<&Type>,
        context: &mut PatternScope<'_, '_>,
    ) -> CheckedPattern {
        let ConstructorInput {
            name,
            dot,
            arguments,
            arguments_start,
            rest,
        } = input;
        let shorthand = dot.is_some();
        let path = normalize(name.text.as_str());
        if !shorthand
            && let Some(record @ Type::Struct(shape)) = context.scope.resolver.type_named(&path)
        {
            let key = shape.key;
            let member = expected.and_then(|expected| expected.members().iter()
                .find(|ty| matches!(ty, Type::Struct(member) if member.key == key && (shape.arguments.is_empty() || member.arguments == shape.arguments))));
            self.check_pattern_type(expected, Some(member.unwrap_or(record)), &name.span);
            let member_shape = match member {
                Some(Type::Struct(member)) => member,
                _ => shape,
            };
            self.references.push(Reference {
                span: name.span.clone(),
                target: DefKey::Item(key),
                kind: SymbolKind::Struct,
            });
            let builder = context.scope.resolver.function(super::BodyKey::Item(key));
            let fields: Vec<_> = builder
                .parameters
                .iter()
                .enumerate()
                .map(|(index, field)| PatternField {
                    name: field.label,
                    ty: member_shape.member_type(field.ty.as_ref()),
                    definition: Some(DefKey::Field { owner: key, index }),
                })
                .collect();
            self.record_pattern_fields(arguments_start, &fields);
            let fields = self.resolve_pattern_fields(
                name,
                arguments.unwrap_or_default(),
                rest,
                &fields,
                context,
            );
            return CheckedPattern::Case(Constructor::Struct(key), fields);
        }
        let enum_variant = if shorthand {
            match expected {
                Some(Type::Enum(ty)) => Some((ty, path.as_str())),
                Some(Type::Union(members)) => {
                    let mut candidates = members.iter().filter_map(|member| {
                        let Type::Enum(ty) = member else { return None };
                        let shape = context.scope.resolver.enum_shape(ty.key)?;
                        (path.is_empty()
                            || shape.variants.iter().any(|variant| {
                                variant.name.is_some_and(|name| name.as_str() == path)
                            }))
                        .then_some(ty)
                    });
                    match (candidates.next(), candidates.next()) {
                        (Some(ty), None) => Some((ty, path.as_str())),
                        (Some(_), Some(_)) => {
                            if !path.is_empty() {
                                self.report(
                                    Code::CannotInferVariant,
                                    format!("more than one union member has variant `.{path}`; qualify its name"),
                                    name.span.clone(),
                                );
                            }
                            self.recover_pattern_fields(arguments, context);
                            return CheckedPattern::Opaque;
                        }
                        _ => None,
                    }
                }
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
                        Code::CannotInferVariant
                    } else {
                        Code::UnknownType
                    },
                    format!("cannot resolve constructor pattern `{}`", name.text),
                    name.span.clone(),
                );
            }
            self.recover_pattern_fields(arguments, context);
            return CheckedPattern::Opaque;
        };
        if let Some(Type::Enum(report)) = context.scope.resolver.lang_type(LangItem::Report)
            && report.key == enumeration.key
        {
            self.report(
                Code::OpaquePattern,
                format!(
                    "`{}` cannot be destructured; bind it and call `report.error()`",
                    report.key.name
                ),
                name.span.clone(),
            );
            self.recover_pattern_fields(arguments, context);
            return CheckedPattern::Opaque;
        }
        let Some(shape) = context.scope.resolver.enum_shape(enumeration.key) else {
            return CheckedPattern::Opaque;
        };
        let separator = name.text.as_str().rfind("::");
        let completion_offset = dot.or_else(|| separator.map(|offset| name.span.start + offset));
        if let Some(offset) = completion_offset {
            self.record_enum_completion(offset, &shape);
        }
        if variant_name.is_empty() {
            return CheckedPattern::Opaque;
        }
        let variant_key = Name::new(variant_name);
        let Some(variant) = shape
            .variants
            .iter()
            .find(|variant| variant.name.is_some_and(|name| name == variant_key))
        else {
            self.report(
                Code::UnknownVariant,
                format!("unknown variant `{variant_name}`"),
                name.span.clone(),
            );
            self.recover_pattern_fields(arguments, context);
            return CheckedPattern::Opaque;
        };
        if let Some(separator) = separator {
            self.references.push(Reference {
                span: name.span.start..name.span.start + separator,
                target: DefKey::Item(enumeration.key),
                kind: SymbolKind::Enum,
            });
        }
        self.references.push(Reference {
            span: name.span.end - variant_name.len()..name.span.end,
            target: DefKey::Variant {
                owner: enumeration.key,
                name: variant_key,
            },
            kind: SymbolKind::Enum,
        });
        let instantiated = expected
            .and_then(|expected| {
                expected.members().iter().find_map(|member| match member {
                    Type::Enum(ty) if ty.key == enumeration.key => Some(ty),
                    _ => None,
                })
            })
            .unwrap_or(enumeration);
        let actual = Type::Enum(instantiated.clone());
        self.check_pattern_type(expected, Some(&actual), &name.span);
        let substitutions: Vec<_> = instantiated.arguments.iter().cloned().map(Some).collect();
        let substitute =
            |ty: &Option<Type>| ty.as_ref().and_then(|ty| ty.substitute(&substitutions));
        let fields = match &variant.payload {
            records::VariantShapePayload::Unit if arguments.is_none() => Vec::new(),
            records::VariantShapePayload::Unit => {
                self.report(
                    Code::ArgumentCount,
                    format!("unit variant `{variant_name}` has no payload"),
                    name.span.clone(),
                );
                self.recover_pattern_fields(arguments, context);
                return CheckedPattern::Opaque;
            }
            records::VariantShapePayload::Positional(payload) => {
                let arguments = arguments.unwrap_or_default();
                match arguments {
                    [] if rest => vec![CheckedPattern::Any],
                    [argument] if argument.label.is_none() => {
                        let ty = substitute(payload);
                        vec![
                            argument
                                .pattern
                                .as_ref()
                                .map_or(CheckedPattern::Opaque, |pattern| {
                                    self.resolve_pattern(pattern, ty.as_ref(), context)
                                }),
                        ]
                    }
                    [argument] => {
                        self.report(
                            Code::ArgumentLabel,
                            format!("variant `{variant_name}` has an unlabeled payload"),
                            argument.span.clone(),
                        );
                        self.recover_pattern_fields(Some(arguments), context);
                        return CheckedPattern::Opaque;
                    }
                    _ => {
                        self.report(
                            Code::ArgumentCount,
                            format!("variant `{variant_name}` takes one payload pattern"),
                            name.span.clone(),
                        );
                        self.recover_pattern_fields(Some(arguments), context);
                        return CheckedPattern::Opaque;
                    }
                }
            }
            records::VariantShapePayload::Named(fields) => {
                let fields: Vec<_> = fields
                    .iter()
                    .map(|(name, ty)| PatternField {
                        name: *name,
                        ty: substitute(ty),
                        definition: name.map(|name| DefKey::VariantField {
                            owner: enumeration.key,
                            variant: variant_key,
                            name,
                        }),
                    })
                    .collect();
                self.record_pattern_fields(arguments_start, &fields);
                self.resolve_pattern_fields(
                    name,
                    arguments.unwrap_or_default(),
                    rest,
                    &fields,
                    context,
                )
            }
        };
        let constructor = Constructor::Variant(enumeration.key, variant_key);
        CheckedPattern::Case(constructor, fields)
    }

    fn resolve_pattern_fields(
        &mut self,
        name: &Text,
        arguments: &[PatternArgument],
        rest: bool,
        fields: &[PatternField],
        context: &mut PatternScope<'_, '_>,
    ) -> Vec<CheckedPattern> {
        let mut checked = vec![CheckedPattern::Any; fields.len()];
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
                        Code::UnknownField,
                        format!("`{}` has no field `{}`", name.text, label.text),
                        label.span.clone(),
                    );
                    return None;
                };
                if index < next {
                    self.report(
                        Code::ArgumentLabel,
                        "pattern fields must appear once in declaration order".into(),
                        label.span.clone(),
                    );
                    return None;
                }
                if let Some(DefKey::Field {
                    owner,
                    index: field,
                }) = fields[index].definition
                    && !context.scope.resolver.field_visible(owner, field)
                {
                    self.report(
                        Code::PrivateMember,
                        format!("field `{}` is private", label.text),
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
                Some(index)
            });
            if argument.label.is_none() {
                self.report(
                    Code::ArgumentLabel,
                    format!("fields of `{}` require labels in patterns", name.text),
                    argument.span.clone(),
                );
            }
            invalid |= resolved.is_none();
            if let Some(pattern) = &argument.pattern {
                let ty = resolved.and_then(|index| fields[index].ty.as_ref());
                let pattern = self.resolve_pattern(pattern, ty, context);
                if let Some(index) = resolved {
                    checked[index] = pattern;
                }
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
                    Code::MissingField,
                    format!(
                        "pattern for `{}` does not mention {}; write `..` to ignore the remaining fields",
                        name.text, missing.join(", "),
                    ),
                    name.span.clone(),
                );
            }
        }
        checked
    }

    fn record_pattern_fields(&mut self, offset: Option<usize>, fields: &[PatternField]) {
        let Some(offset) = offset else { return };
        let labels = fields
            .iter()
            .filter_map(|field| {
                let name = field.name?;
                let signature = field
                    .ty
                    .as_ref()
                    .map_or_else(|| format!("{name}:"), |ty| format!("{name}: {ty}"));
                Some((name, signature))
            })
            .collect();
        self.pattern_fields
            .push(crate::semantic::model::PatternFields { offset, labels });
    }

    fn recover_pattern_fields(
        &mut self,
        arguments: Option<&[PatternArgument]>,
        context: &mut PatternScope<'_, '_>,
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
