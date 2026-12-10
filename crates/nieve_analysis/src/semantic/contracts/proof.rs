use std::{collections::HashSet, ops::Range};

use nieve_base::{Diagnostic, Name};

use crate::ast::{
    Argument, Block, DollarKind, Expr, ForLoop, Function, JumpKind, Pattern, PatternKind,
    Statement, WhileLoop,
};

use super::{Contract, Contracts, Outcome, Type};
use crate::semantic::{CoreTypes, Resolver, core, model::FunctionInfo};

#[derive(Default, PartialEq, Eq)]
pub(crate) struct Proof {
    pub(crate) verified: Contracts,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

pub(crate) fn declaration(
    function: &FunctionInfo,
    syntax: &Function,
    resolver: &dyn Resolver,
    core_types: &CoreTypes,
) -> Proof {
    let Some(block) = syntax.body.as_ref() else {
        let intrinsics =
            resolver.allows_compiler_attributes(nieve_syntax::ProjectPermission::Intrinsics);
        return Proof {
            verified: if core::bodyless_kind(syntax, intrinsics, false)
                == Some(core::BodylessKind::Intrinsic)
            {
                Contracts::from_declarations(&function.contracts)
            } else {
                Contracts::default()
            },
            diagnostics: Vec::new(),
        };
    };
    let names: Vec<_> = function
        .parameters
        .iter()
        .map(|parameter| parameter.binding.as_ref().map(|binding| binding.text))
        .collect();
    let mut proof = Proof::default();
    for declared in &function.contracts {
        let span = syntax.annotations.get(declared.annotation).map_or_else(
            || block.span.start..block.span.start,
            |annotation| annotation.name.span.clone(),
        );
        let slot = slot_of(&declared.contract);
        let ty = function
            .parameters
            .get(slot)
            .and_then(|parameter| parameter.ty.as_ref());
        match verify(
            &declared.contract,
            &names,
            ty,
            block,
            resolver,
            core_types,
            span,
        ) {
            Some(diagnostic) => proof.diagnostics.push(diagnostic),
            None => proof.verified.push(declared.contract.clone()),
        }
    }
    proof
}

pub(in crate::semantic) fn slot_of(contract: &Contract) -> usize {
    match contract {
        Contract::CallsInPlace { slot, .. }
        | Contract::Negates { slot }
        | Contract::Implies { slot, .. } => *slot,
    }
}

pub(in crate::semantic) fn verify(
    contract: &Contract,
    names: &[Option<Name>],
    slot_type: Option<&Type>,
    block: &Block,
    resolver: &dyn Resolver,
    core_types: &CoreTypes,
    span: Range<usize>,
) -> Option<Diagnostic> {
    let name = names.get(slot_of(contract)).copied().flatten()?;
    let checker = Checker {
        name,
        resolver,
        core_types,
    };
    let scope = Bindings {
        shadowed: false,
        bound: names.iter().copied().flatten().collect(),
    };
    let flow = checker.block(block, scope.clone());
    match contract {
        Contract::CallsInPlace { .. } if flow.escapes => Some(Diagnostic {
            code: "nv::contract::escaping_callback",
            message: format!("callback `{name}` can escape the call"),
            span,
        }),
        Contract::CallsInPlace { count, .. }
            if join(flow.normal, flow.local_exits())
                .is_some_and(|(min, max)| !count.allows(min, max)) =>
        {
            Some(Diagnostic {
                code: "nv::contract::invocation_count",
                message: format!(
                    "callback `{name}` does not satisfy `.{count:?}` on every normal exit"
                ),
                span,
            })
        }
        Contract::Implies {
            outcome, target, ..
        } if join(flow.normal, flow.local_exits()).is_some()
            && !slot_type
                .is_some_and(|ty| ty.members().iter().all(|member| member.inhabits(target)))
            && !checker.implies(block, scope, *outcome, target, false) =>
        {
            Some(Diagnostic {
                code: "nv::contract::unverified",
                message: format!("cannot prove that `{name}` has type `{target}` for this outcome"),
                span,
            })
        }
        _ => None,
    }
}

fn incompatible_outcome(result: Option<&Expr>, outcome: Outcome) -> bool {
    matches!((result, outcome), (Some(Expr::Boolean(value)), Outcome::Bool(wanted))
        if (value.text == "true") != wanted)
}

#[derive(Clone)]
struct Bindings {
    shadowed: bool,
    bound: HashSet<Name>,
}

impl Bindings {
    fn bind(&mut self, name: Name, tracked: Name) {
        self.shadowed |= name == tracked;
        self.bound.insert(name);
    }

    fn pattern(&mut self, pattern: &Pattern, tracked: Name) {
        match &pattern.kind {
            PatternKind::Bind(name) => self.bind(name.text, tracked),
            PatternKind::Constructor {
                arguments: Some(arguments),
                ..
            } => {
                for pattern in arguments.iter().filter_map(|arg| arg.pattern.as_ref()) {
                    self.pattern(pattern, tracked);
                }
            }
            _ => {}
        }
        if let Some(alias) = &pattern.alias {
            self.bind(alias.text, tracked);
        }
    }
}

type Counts = Option<(u8, u8)>;

#[derive(Clone, Copy)]
struct Flow {
    // Counts saturate at two, which represents two or more invocations.
    normal: Counts,
    stopped: Counts,
    returned: Counts,
    given: Counts,
    invokes: bool,
    escapes: bool,
}

fn join(left: Counts, right: Counts) -> Counts {
    match (left, right) {
        (Some((a, b)), Some((c, d))) => Some((a.min(c), b.max(d))),
        (left, right) => left.or(right),
    }
}

impl Flow {
    const NORMAL: Self = Self {
        normal: Some((0, 0)),
        stopped: None,
        returned: None,
        given: None,
        invokes: false,
        escapes: false,
    };
    const EMPTY: Self = Self {
        normal: None,
        ..Self::NORMAL
    };
    const ESCAPE: Self = Self {
        escapes: true,
        ..Self::NORMAL
    };
    const INVOKE: Self = Self {
        normal: Some((1, 1)),
        invokes: true,
        ..Self::NORMAL
    };

    fn then(self, next: Self) -> Self {
        let Some((lo, hi)) = self.normal else {
            return self;
        };
        let after = |count: Counts| count.map(|(min, max)| ((lo + min).min(2), (hi + max).min(2)));
        Self {
            normal: after(next.normal),
            stopped: join(self.stopped, after(next.stopped)),
            returned: join(self.returned, after(next.returned)),
            given: join(self.given, after(next.given)),
            invokes: self.invokes || next.invokes,
            escapes: self.escapes || next.escapes,
        }
    }

    fn either(self, other: Self) -> Self {
        Self {
            normal: join(self.normal, other.normal),
            stopped: join(self.stopped, other.stopped),
            returned: join(self.returned, other.returned),
            given: join(self.given, other.given),
            invokes: self.invokes || other.invokes,
            escapes: self.escapes || other.escapes,
        }
    }

    fn may_stop(mut self) -> Self {
        self.stopped = join(self.stopped, self.normal);
        self
    }

    fn stop(mut self) -> Self {
        self.stopped = join(self.stopped, self.normal.take());
        self
    }

    fn return_from_body(mut self) -> Self {
        self.returned = join(self.returned, self.normal.take());
        self
    }

    fn give_from_lambda(mut self) -> Self {
        self.given = join(self.given, self.normal.take());
        self
    }

    fn local_exits(&self) -> Counts {
        join(self.returned, self.given)
    }

    fn with_cleanup(self, cleanup: Self) -> Self {
        let add = |before: Counts, after: Counts| {
            let (a, b) = before?;
            let (c, d) = after?;
            Some(((a + c).min(2), (b + d).min(2)))
        };
        let exits = join(join(self.normal, self.stopped), self.local_exits());
        Self {
            normal: add(self.normal, cleanup.normal),
            stopped: join(
                add(self.stopped, cleanup.normal),
                add(exits, cleanup.stopped),
            ),
            returned: add(self.returned, cleanup.normal),
            given: add(self.given, cleanup.normal),
            invokes: self.invokes || cleanup.invokes,
            escapes: self.escapes || cleanup.escapes,
        }
    }

    fn catch(mut self) -> Self {
        self.normal = join(join(self.normal, self.stopped.take()), self.given.take());
        self
    }

    fn deferred(self) -> Self {
        if self.escapes || self.invokes {
            Self::ESCAPE
        } else {
            Self::NORMAL
        }
    }
}

struct Checker<'s> {
    name: Name,
    resolver: &'s dyn Resolver,
    core_types: &'s CoreTypes,
}

impl Checker<'_> {
    fn implies(
        &self,
        block: &Block,
        scope: Bindings,
        outcome: Outcome,
        tested: &Type,
        proved: bool,
    ) -> bool {
        self.implies_in_block(block, scope, outcome, tested, proved, true)
    }

    fn implies_in_block(
        &self,
        block: &Block,
        mut scope: Bindings,
        outcome: Outcome,
        tested: &Type,
        mut proved: bool,
        tail_is_result: bool,
    ) -> bool {
        for statement in &block.statements {
            match statement {
                Statement::Defer(_) => {}
                Statement::Binding(binding) => {
                    if self
                        .optional(binding.value.as_ref(), &scope)
                        .normal
                        .is_none()
                    {
                        return true;
                    }
                    if let Some(name) = &binding.name {
                        scope.bind(name.text, self.name);
                    }
                    if let Some(pattern) = &binding.pattern {
                        scope.pattern(pattern, self.name);
                    }
                }
                Statement::Expression {
                    value:
                        Some(
                            expr @ Expr::If {
                                condition,
                                pattern: None,
                                then_branch,
                                else_branch,
                                ..
                            },
                        ),
                    ..
                } => {
                    let flow = self.expression(expr, &scope);
                    if !proved && flow.local_exits().is_some() {
                        let yes = self.test_when(condition, true, tested, &scope);
                        let no = self.test_when(condition, false, tested, &scope);
                        if !self.implies_in_block(
                            then_branch,
                            scope.clone(),
                            outcome,
                            tested,
                            yes,
                            false,
                        ) || else_branch.as_ref().is_some_and(|otherwise| {
                            !self.implies_in_block(
                                otherwise,
                                scope.clone(),
                                outcome,
                                tested,
                                no,
                                false,
                            )
                        }) {
                            return false;
                        }
                    }
                    if flow.normal.is_none() {
                        return true;
                    }
                    if self.block(then_branch, scope.clone()).normal.is_none() {
                        proved |= self.test_when(condition, false, tested, &scope);
                    }
                    if let Some(branch) = else_branch
                        && self.block(branch, scope.clone()).normal.is_none()
                    {
                        proved |= self.test_when(condition, true, tested, &scope);
                    }
                }
                Statement::Expression { value, .. } => {
                    let flow = self.optional(value.as_ref(), &scope);
                    if flow.local_exits().is_some() && !proved {
                        return value
                            .as_ref()
                            .is_some_and(|expr| self.return_proves(expr, outcome, tested, &scope));
                    }
                    if flow.normal.is_none() {
                        return true;
                    }
                }
                Statement::Assignment { target, value, .. } => {
                    if !proved
                        && self
                            .optional(target.as_ref(), &scope)
                            .then(self.optional(value.as_ref(), &scope))
                            .returned
                            .is_some()
                    {
                        return false;
                    }
                }
                Statement::While(loop_) => {
                    if !proved && self.loop_flow(loop_, &scope).local_exits().is_some() {
                        return false;
                    }
                }
                Statement::For(loop_) => {
                    if !proved && self.for_flow(loop_, &scope).local_exits().is_some() {
                        return false;
                    }
                }
            }
        }

        if proved {
            return true;
        }
        let Some(tail) = &block.tail else {
            return !tail_is_result;
        };
        if self.expression(tail, &scope).local_exits().is_some() {
            return self.return_proves(tail, outcome, tested, &scope);
        }
        if !tail_is_result || incompatible_outcome(Some(tail), outcome) {
            return true;
        }
        match tail {
            Expr::If {
                condition,
                pattern: None,
                then_branch,
                else_branch,
                ..
            } => {
                self.implies(
                    then_branch,
                    scope.clone(),
                    outcome,
                    tested,
                    self.test_when(condition, true, tested, &scope),
                ) && else_branch.as_deref().is_some_and(|branch| {
                    self.implies(
                        branch,
                        scope.clone(),
                        outcome,
                        tested,
                        self.test_when(condition, false, tested, &scope),
                    )
                })
            }
            _ if self.expression(tail, &scope).normal.is_none() => true,
            _ => match outcome {
                Outcome::Bool(wanted) => self.test_when(tail, wanted, tested, &scope),
                Outcome::Normal => false,
            },
        }
    }

    fn return_proves(
        &self,
        expression: &Expr,
        outcome: Outcome,
        tested: &Type,
        scope: &Bindings,
    ) -> bool {
        let Expr::Jump {
            kind: JumpKind::Return | JumpKind::Give,
            value,
            ..
        } = expression
        else {
            return false;
        };
        let Some(value) = value.as_deref() else {
            return false;
        };
        incompatible_outcome(Some(value), outcome)
            || matches!(outcome, Outcome::Bool(wanted) if self.test_when(value, wanted, tested, scope))
    }

    fn test_when(&self, expr: &Expr, wanted: bool, tested: &Type, scope: &Bindings) -> bool {
        let Expr::Call {
            callee, arguments, ..
        } = expr
        else {
            return false;
        };
        let Some(Expr::Name(callee)) = callee.as_deref() else {
            return false;
        };
        let target = self.unique_callee(callee.text, scope);
        if let Some(slot) = target.and_then(|target| {
            target
                .contracts
                .iter()
                .find_map(|declaration| match declaration.contract {
                    Contract::Negates { slot } => Some(slot),
                    _ => None,
                })
        }) {
            return arguments
                .get(slot)
                .and_then(|argument| argument.value.as_ref())
                .is_some_and(|value| self.test_when(value, !wanted, tested, scope));
        }
        match target.and_then(|target| target.const_intrinsic) {
            Some(crate::eval::Intrinsic::TypeTest) if wanted && !scope.shadowed => {
                let Some((_, name, ty)) = super::schema::test_call(expr) else {
                    return false;
                };
                let Some((target, arguments)) = ty.named() else {
                    return false;
                };
                if name.text != self.name || !arguments.is_empty() {
                    return false;
                }
                let path = super::super::module::normalize(target.text.as_str());
                self.resolver
                    .type_named(&path)
                    .cloned()
                    .or_else(|| {
                        self.resolver
                            .builtin_alias(&path)
                            .map(|info| Type::Builtin(info.primitive))
                    })
                    .or_else(|| self.core_types.builtin_type(&path))
                    .is_some_and(|actual| actual == *tested)
            }
            _ => false,
        }
    }

    fn block(&self, block: &Block, mut scope: Bindings) -> Flow {
        let mut flow = Flow::NORMAL;
        let mut registered = Vec::new();
        for statement in &block.statements {
            let next = match statement {
                Statement::Defer(defer) => {
                    if flow.normal.is_none() {
                        break;
                    }
                    let mut cleanup_scope = scope.clone();
                    if let Some(exit) = &defer.exit {
                        cleanup_scope.bind(exit.text, self.name);
                    }
                    registered.push((flow, self.block(&defer.body, cleanup_scope)));
                    flow = Flow::NORMAL;
                    continue;
                }
                Statement::While(loop_) => self.loop_flow(loop_, &scope),
                Statement::For(loop_) => self.for_flow(loop_, &scope),
                Statement::Binding(binding) => {
                    let mut next = self.optional(binding.value.as_ref(), &scope);
                    if let Some(branch) = &binding.else_branch {
                        let failure = self.block(branch, scope.clone());
                        next = next.then(Flow::NORMAL.either(failure));
                    }
                    if let Some(name) = &binding.name {
                        scope.bind(name.text, self.name);
                    }
                    if let Some(pattern) = &binding.pattern {
                        scope.pattern(pattern, self.name);
                    }
                    next
                }
                Statement::Assignment { target, value, .. } => self
                    .optional(target.as_ref(), &scope)
                    .then(self.optional(value.as_ref(), &scope)),
                Statement::Expression { value, .. } => self.optional(value.as_ref(), &scope),
            };
            flow = flow.then(next);
        }
        let suffix = flow.then(self.optional(block.tail.as_ref(), &scope));
        registered
            .into_iter()
            .rev()
            .fold(suffix, |suffix, (prefix, cleanup)| {
                prefix.then(suffix.with_cleanup(cleanup))
            })
    }

    fn loop_flow(&self, loop_: &WhileLoop, scope: &Bindings) -> Flow {
        let condition = self.optional(loop_.condition.as_ref(), scope);
        if matches!(&loop_.condition, Some(Expr::Boolean(value)) if value.text == "false")
            && loop_.pattern.is_none()
        {
            return condition;
        }
        let mut inner = scope.clone();
        if let Some(pattern) = &loop_.pattern {
            inner.pattern(pattern, self.name);
        }
        let body = self.block(&loop_.body, inner);
        Self::repeated_flow(condition, body)
    }

    fn for_flow(&self, loop_: &ForLoop, scope: &Bindings) -> Flow {
        let iterable = self.optional(loop_.iterable.as_ref(), scope);
        let mut inner = scope.clone();
        if let Some(pattern) = &loop_.pattern {
            inner.pattern(pattern, self.name);
        }
        iterable.then(Self::repeated_flow(
            Flow::NORMAL,
            self.block(&loop_.body, inner),
        ))
    }

    fn repeated_flow(condition: Flow, body: Flow) -> Flow {
        let invokes = condition.invokes || body.invokes;
        let widened = if invokes { (0, 2) } else { (0, 0) };
        Flow {
            normal: Some(widened),
            returned: join(condition.returned, body.returned).map(|_| widened),
            given: join(condition.given, body.given).map(|_| widened),
            stopped: join(condition.stopped, body.stopped).map(|_| widened),
            invokes,
            escapes: condition.escapes || body.escapes,
        }
    }

    fn expression(&self, expr: &Expr, scope: &Bindings) -> Flow {
        match expr {
            Expr::Jump {
                kind: JumpKind::Return,
                value,
                ..
            } => self.optional(value.as_deref(), scope).return_from_body(),
            Expr::Jump {
                kind: JumpKind::Give,
                value,
                ..
            } => self.optional(value.as_deref(), scope).give_from_lambda(),
            Expr::Jump { .. } => Flow::EMPTY,
            Expr::Name(_) | Expr::Dollar { .. } if self.is_callback(expr, scope) => Flow::ESCAPE,
            Expr::Block(block) => {
                let flow = self.block(block, scope.clone());
                // A bare block with a contextual function type can be an implicit lambda.
                flow.either(flow.deferred())
            }
            Expr::Lambda {
                parameters, body, ..
            } => {
                let mut scope = scope.clone();
                for parameter in parameters {
                    if let Some(binding) = &parameter.binding {
                        scope.bind(binding.text, self.name);
                    }
                }
                self.block(body, scope).deferred()
            }
            Expr::If {
                condition,
                pattern,
                then_branch,
                else_branch,
                ..
            } => {
                let test = self.expression(condition, scope);
                let mut then_scope = scope.clone();
                if let Some(pattern) = pattern {
                    then_scope.pattern(pattern, self.name);
                }
                let then = self.block(then_branch, then_scope);
                let otherwise = else_branch
                    .as_ref()
                    .map_or(Flow::NORMAL, |block| self.block(block, scope.clone()));
                let branches = match condition.as_ref() {
                    Expr::Boolean(value) if pattern.is_none() && value.text == "true" => then,
                    Expr::Boolean(_) if pattern.is_none() => otherwise,
                    _ => then.either(otherwise),
                };
                test.then(branches)
            }
            Expr::Match {
                scrutinee, arms, ..
            } => {
                let mut branches = Flow::EMPTY;
                let mut prior = Flow::NORMAL;
                for arm in arms {
                    let mut scope = scope.clone();
                    if let Some(pattern) = &arm.pattern {
                        scope.pattern(pattern, self.name);
                    }
                    let guard = self.optional(arm.guard.as_ref(), &scope);
                    let branch = guard.then(self.optional(arm.value.as_ref(), &scope));
                    branches = branches.either(prior.then(branch));
                    // A failed guard can invoke the callback before a later arm is selected.
                    prior = prior.then(Flow::NORMAL.either(guard));
                }
                self.expression(scrutinee, scope).then(branches)
            }
            Expr::Call {
                callee, arguments, ..
            } => self.call(callee.as_deref(), arguments, scope),
            Expr::PartialApply {
                callee, arguments, ..
            } => self
                .optional(callee.as_deref(), scope)
                .then(self.arguments(arguments, scope)),
            Expr::Pipeline { left, stage, .. } => {
                let stage = if self.is_callback(stage, scope) {
                    Flow::INVOKE
                } else {
                    self.expression(stage, scope)
                };
                self.expression(left, scope).then(stage)
            }
            Expr::Compose { left, stage, .. } => self
                .expression(left, scope)
                .then(self.expression(stage, scope)),
            Expr::Field { base, .. } | Expr::Borrow { target: base, .. } => {
                self.expression(base, scope)
            }
            Expr::Construct { arguments, .. }
            | Expr::VariantShorthand {
                arguments: Some(arguments),
                ..
            } => self.arguments(arguments, scope),
            Expr::Collection { items, .. } => items.iter().fold(Flow::NORMAL, |flow, item| {
                flow.then(self.optional(item.key.as_ref(), scope))
                    .then(self.expression(&item.value, scope))
            }),
            _ => Flow::NORMAL,
        }
    }

    fn call(&self, callee: Option<&Expr>, arguments: &[Argument], scope: &Bindings) -> Flow {
        if callee.is_some_and(|callee| self.is_callback(callee, scope)) {
            return self
                .arguments(arguments, scope)
                .then(Flow::INVOKE.may_stop());
        }

        let family = callee.and_then(|expr| match expr {
            Expr::Name(name) => self.callable_family(name.text, scope),
            _ => None,
        });
        let target = family.as_deref().and_then(|family| match family {
            [key] => Some(self.resolver.function(*key)),
            _ => None,
        });
        let mut flow = self.optional(callee, scope);
        for (position, argument) in arguments.iter().enumerate() {
            let Some(value) = &argument.value else {
                continue;
            };
            let argument_flow = match value {
                Expr::Block(block)
                    if target.is_some_and(|target| target.defers_argument(position)) =>
                {
                    self.block(block, scope.clone()).catch()
                }
                Expr::Block(block) => self.block(block, scope.clone()).deferred(),
                _ => self.expression(value, scope),
            };
            flow = flow.then(argument_flow);
        }
        if family.is_some_and(|family| {
            !family.is_empty()
                && family.iter().all(|&key| {
                    self.resolver
                        .function(key)
                        .return_type
                        .as_ref()
                        .is_some_and(Type::is_never)
                })
        }) {
            flow.stop()
        } else if target.is_none_or(|target| target.error_type.is_some()) {
            flow.may_stop()
        } else {
            flow
        }
    }

    fn callable_family(
        &self,
        name: Name,
        scope: &Bindings,
    ) -> Option<std::borrow::Cow<'_, [super::super::BodyKey]>> {
        if scope.bound.contains(&name) {
            return None;
        }
        if let Some((module, member)) = name.as_str().rsplit_once("::") {
            return self
                .resolver
                .qualified(module, member)
                .map(std::borrow::Cow::Owned);
        }
        self.resolver.family(name)
    }

    fn unique_callee(&self, name: Name, scope: &Bindings) -> Option<&FunctionInfo> {
        let family = self.callable_family(name, scope)?;
        let [key] = family.as_ref() else { return None };
        Some(self.resolver.function(*key))
    }

    fn arguments(&self, arguments: &[Argument], scope: &Bindings) -> Flow {
        arguments.iter().fold(Flow::NORMAL, |flow, argument| {
            flow.then(self.optional(argument.value.as_ref(), scope))
        })
    }

    fn optional(&self, value: Option<&Expr>, scope: &Bindings) -> Flow {
        value.map_or(Flow::NORMAL, |value| self.expression(value, scope))
    }

    fn is_callback(&self, expression: &Expr, scope: &Bindings) -> bool {
        !scope.shadowed
            && match expression {
                Expr::Name(name) => name.text == self.name,
                Expr::Dollar {
                    kind: DollarKind::Implicit(slot),
                    ..
                } => self.name.as_str() == format!("${slot}"),
                _ => false,
            }
    }
}
