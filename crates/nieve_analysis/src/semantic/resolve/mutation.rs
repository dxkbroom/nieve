use super::{
    Body, CallSite, DefKey, DollarKind, Expr, Name, Primitive, Scope, SemanticModel, Text, Type,
    expression_span,
};
use crate::ast::BindingKind;
use crate::semantic::model::CallFix;

#[derive(PartialEq, Eq)]
struct PlaceKey {
    root: DefKey,
    fields: Vec<Name>,
}

impl PlaceKey {
    fn overlaps(&self, other: &Self) -> bool {
        self.root == other.root
            && (self.fields.starts_with(&other.fields) || other.fields.starts_with(&self.fields))
    }
}

pub(super) struct Slot {
    pub(super) label: Option<Name>,
    pub(super) mutable: bool,
    pub(super) ty: Option<Type>,
}

fn target(value: &Expr) -> &Expr {
    match value {
        Expr::Borrow { target, .. } => target,
        _ => value,
    }
}

fn topic(value: &Expr) -> bool {
    matches!(
        target(value),
        Expr::Dollar {
            kind: DollarKind::Topic,
            ..
        }
    )
}

fn receiver(index: usize, argument: &crate::ast::Argument) -> bool {
    index == 0 && argument.span == (0..0)
}

pub(super) fn matches_modes(
    call: CallSite<'_>,
    slots: &[usize],
    mutable: impl Fn(usize) -> bool,
) -> bool {
    call.arguments
        .iter()
        .zip(slots)
        .enumerate()
        .all(|(index, (argument, &slot))| {
            receiver(index, argument)
                || matches!(argument.value, Some(Expr::Borrow { .. })) == mutable(slot)
        })
}

impl SemanticModel {
    pub(super) fn is_writable_binding(&self, name: &Text, body: Body<'_>) -> bool {
        if let Some(local) = self
            .visible_locals(name.span.start)
            .find(|local| local.name == name.text)
        {
            local.kind == BindingKind::Var
        } else {
            body.function
                .bindings
                .get(&name.text)
                .copied()
                .flatten()
                .filter(|&slot| slot < body.parameters)
                .is_some_and(|slot| body.function.parameters[slot].mutable)
        }
    }

    fn place_identity(
        &self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<(PlaceKey, Type, bool)> {
        let name = match expression {
            Expr::Name(name) => name.clone(),
            Expr::Dollar {
                kind: DollarKind::Implicit(slot),
                span,
            } => Text {
                text: super::implicit_parameter_name(*slot),
                span: span.clone(),
            },
            Expr::Field { base, name, .. } => {
                let (mut key, ty, writable) = self.place_identity(base, body, scope)?;
                let ty = self.refined_type(base, body, scope).unwrap_or(ty);
                let Type::Struct(shape) = ty else {
                    return None;
                };
                let owner = shape.key;
                let builder = scope.resolver.function(super::BodyKey::Item(owner));
                let (index, field) = builder
                    .parameters
                    .iter()
                    .enumerate()
                    .find(|(_, field)| field.label == Some(name.text))?;
                key.fields.push(name.text);
                let field_mutable = *scope.resolver.mutable_fields(owner)?.get(index)?;
                return Some((
                    key,
                    shape.member_type(field.ty.as_ref())?,
                    writable && field_mutable,
                ));
            }
            _ => return None,
        };
        let (root, ty, writable) = if let Some(local) = self
            .visible_locals(name.span.start)
            .find(|local| local.name == name.text)
        {
            (local.key, local.ty.clone()?, local.kind == BindingKind::Var)
        } else {
            let slot = (*body.function.bindings.get(&name.text)?)?;
            if slot >= body.parameters {
                return None;
            }
            let parameter = &body.function.parameters[slot];
            (
                parameter.binding_id?,
                parameter.ty.clone()?,
                parameter.mutable,
            )
        };
        Some((
            PlaceKey {
                root,
                fields: Vec::new(),
            },
            ty,
            writable,
        ))
    }

    pub(super) fn check_var_capture(&mut self, name: &Text, body: Body<'_>) {
        if body.lambda.is_none() {
            return;
        }
        let depth = if let Some(local) = self
            .visible_locals(name.span.start)
            .find(|local| local.name == name.text)
        {
            local.var_parameter_depth
        } else {
            body.function
                .bindings
                .get(&name.text)
                .copied()
                .flatten()
                .filter(|&slot| body.function.parameters[slot].mutable)
                .map(|_| 0)
        };
        if let Some(depth) = depth
            && super::control_flow::LambdaFrame::escapes_between(body.lambda, depth)
        {
            self.report(
                "nv::semantic::var_capture_escapes",
                format!(
                    "an escaping lambda cannot capture writable-place parameter `{}`",
                    name.text
                ),
                name.span.clone(),
            );
        }
    }

    pub(super) fn resolve_borrow(
        &mut self,
        target: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if topic(target) {
            return self.resolve_expression(target, body, scope);
        }
        let (ty, writable) = self.place(target, body, scope);
        if ty.is_some() && !writable {
            self.report(
                "nv::semantic::not_writable_place",
                "`&` requires a writable place".into(),
                expression_span(target),
            );
        }
        // Mutating the place can invalidate refinements used by later statements.
        if writable {
            self.track_write(target, body);
        }
        ty
    }

    pub(super) fn reject_borrows(&mut self, arguments: &[crate::ast::Argument]) {
        for argument in arguments {
            if let Some(value @ Expr::Borrow { .. }) = &argument.value {
                self.report(
                    "nv::semantic::unexpected_ampersand",
                    "this argument is passed by value; remove `&`".into(),
                    expression_span(value),
                );
            }
        }
    }

    pub(super) fn check_call_places(
        &mut self,
        call: CallSite<'_>,
        slots: &[usize],
        parameter: impl Fn(usize) -> Slot,
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        if !slots.iter().any(|&slot| parameter(slot).mutable) {
            self.reject_borrows(call.arguments);
            return;
        }
        let partial = call
            .arguments
            .iter()
            .any(crate::ast::Argument::is_partial_hole);
        let mut places = Vec::<(PlaceKey, bool)>::new();
        for (index, (argument, &slot)) in call.arguments.iter().zip(slots).enumerate() {
            let Some(value) = &argument.value else {
                continue;
            };
            let parameter = parameter(slot);
            let implicit = receiver(index, argument);
            let borrowed = matches!(value, Expr::Borrow { .. });
            if parameter.mutable && topic(value) {
                self.report(
                    "nv::semantic::pipeline_var_slot",
                    "a pipeline passes values; this slot needs a writable place".into(),
                    expression_span(value),
                );
                continue;
            }
            if parameter.mutable && !borrowed && !implicit {
                let name = parameter.label.map_or_else(
                    || "this parameter".to_owned(),
                    |label| format!("`{label}:`"),
                );
                self.report(
                    "nv::semantic::missing_ampersand",
                    format!("{name} needs a writable place passed with `&`"),
                    expression_span(value),
                );
                continue;
            }
            if !parameter.mutable && borrowed {
                self.reject_borrows(std::slice::from_ref(argument));
                continue;
            }
            if partial && parameter.mutable && !argument.is_partial_hole() {
                self.report(
                    "nv::semantic::var_capture_escapes",
                    "a partial application cannot retain a borrowed writable place; use `&$`"
                        .into(),
                    expression_span(value),
                );
                continue;
            }
            let value = target(value);
            let place = self.place_identity(value, body, scope);
            if parameter.mutable
                && implicit
                && place.as_ref().is_none_or(|(_, _, writable)| !writable)
            {
                self.immutable_receiver(call.callee, value);
                continue;
            }
            if let Some((_, actual, true)) = &place
                && parameter.mutable
                && let Some(expected) = &parameter.ty
                && expected != actual
                && !expected.contains_hole()
                && actual != &Type::Builtin(Primitive::Never)
            {
                self.report(
                    "nv::semantic::argument_type",
                    format!("a writable place needs type `{expected}`, found `{actual}`"),
                    expression_span(value),
                );
            }
            let mut accesses = Vec::new();
            if let Some((key, _, writable)) = place {
                accesses.push((key, parameter.mutable));
                if implicit && parameter.mutable && writable {
                    self.track_write(value, body);
                }
            } else if !parameter.mutable
                && !(matches!(value, Expr::Block(_))
                    && matches!(parameter.ty, Some(Type::Function(_))))
            {
                self.argument_accesses(value, body, scope, &mut accesses);
            }
            if accesses.iter().any(|(key, writable)| {
                places
                    .iter()
                    .any(|(other, writing)| (*writing || *writable) && key.overlaps(other))
            }) {
                self.report(
                    "nv::semantic::exclusive_access",
                    "overlapping places cannot be used in the same call when one is writable"
                        .into(),
                    expression_span(value),
                );
            }
            places.extend(accesses);
        }
    }

    fn argument_accesses(
        &self,
        value: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
        accesses: &mut Vec<(PlaceKey, bool)>,
    ) {
        let value_target = target(value);
        if let Some((key, _, _)) = self.place_identity(value_target, body, scope) {
            accesses.push((key, matches!(value, Expr::Borrow { .. })));
            return;
        }
        let visit = |child: &Expr, accesses: &mut Vec<_>| {
            self.argument_accesses(child, body, scope, accesses);
        };
        match value_target {
            Expr::Call {
                callee, arguments, ..
            }
            | Expr::PartialApply {
                callee, arguments, ..
            } => {
                for child in callee
                    .iter()
                    .map(Box::as_ref)
                    .chain(arguments.iter().filter_map(|arg| arg.value.as_ref()))
                {
                    visit(child, accesses);
                }
            }
            Expr::VariantShorthand {
                arguments: Some(arguments),
                ..
            }
            | Expr::Construct { arguments, .. } => {
                for child in arguments.iter().filter_map(|arg| arg.value.as_ref()) {
                    visit(child, accesses);
                }
            }
            Expr::Field { base, .. } => visit(base, accesses),
            Expr::Pipeline { left, stage, .. } | Expr::Compose { left, stage, .. } => {
                visit(left, accesses);
                visit(stage, accesses);
            }
            Expr::Collection { items, .. } => {
                for child in items
                    .iter()
                    .flat_map(|item| item.key.iter().chain([&item.value]))
                {
                    visit(child, accesses);
                }
            }
            Expr::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                visit(condition, accesses);
                for block in std::iter::once(then_branch).chain(else_branch) {
                    self.block_accesses(block, body, scope, accesses);
                }
            }
            Expr::Match {
                scrutinee, arms, ..
            } => {
                visit(scrutinee, accesses);
                for child in arms
                    .iter()
                    .flat_map(|arm| arm.guard.iter().chain(&arm.value))
                {
                    visit(child, accesses);
                }
            }
            Expr::Jump {
                value: Some(value), ..
            } => visit(value, accesses),
            Expr::Block(block) => self.block_accesses(block, body, scope, accesses),
            _ => {}
        }
    }

    fn block_accesses(
        &self,
        block: &crate::ast::Block,
        body: Body<'_>,
        scope: Scope<'_>,
        accesses: &mut Vec<(PlaceKey, bool)>,
    ) {
        use crate::ast::Statement;
        for statement in &block.statements {
            match statement {
                Statement::Binding(binding) => {
                    if let Some(value) = &binding.value {
                        self.argument_accesses(value, body, scope, accesses);
                    }
                    if let Some(branch) = &binding.else_branch {
                        self.block_accesses(branch, body, scope, accesses);
                    }
                }
                Statement::Assignment { target, value, .. } => {
                    if let Some((key, _, _)) = target
                        .as_ref()
                        .and_then(|target| self.place_identity(target, body, scope))
                    {
                        accesses.push((key, true));
                    }
                    if let Some(value) = value {
                        self.argument_accesses(value, body, scope, accesses);
                    }
                }
                Statement::Expression {
                    value: Some(value), ..
                } => {
                    self.argument_accesses(value, body, scope, accesses);
                }
                Statement::While(loop_) => {
                    if let Some(condition) = &loop_.condition {
                        self.argument_accesses(condition, body, scope, accesses);
                    }
                    self.block_accesses(&loop_.body, body, scope, accesses);
                }
                Statement::For(loop_) => {
                    if let Some(iterable) = &loop_.iterable {
                        self.argument_accesses(iterable, body, scope, accesses);
                    }
                    self.block_accesses(&loop_.body, body, scope, accesses);
                }
                Statement::Defer(defer) => self.block_accesses(&defer.body, body, scope, accesses),
                Statement::Expression { value: None, .. } => {}
            }
        }
        if let Some(tail) = &block.tail {
            self.argument_accesses(tail, body, scope, accesses);
        }
    }

    fn immutable_receiver(&mut self, method: &Text, value: &Expr) {
        let span = expression_span(value);
        let diagnostic = crate::Diagnostic {
            code: "nv::semantic::immutable_receiver",
            message: format!(
                "`{}` takes `var self` and needs a writable receiver",
                method.text
            ),
            span,
        };
        let fix = if let Expr::Name(name) = value {
            self.visible_locals(name.span.start)
                .find(|local| local.name == name.text)
                .and_then(|local| local.let_keyword.clone())
                .map(|keyword| (name.text, keyword))
        } else {
            None
        };
        if let Some((name, keyword)) = fix {
            self.call_fixes.push(CallFix {
                diagnostic: diagnostic.clone(),
                label: format!("`var {name}`"),
                edits: vec![(keyword, "var".into())],
            });
        }
        self.diagnostics.push(diagnostic);
    }
}
