//! Lower an already-resolved expression into the compile-time evaluator's instruction set.

use std::cell::Cell;

use crate::eval::{
    self, CompilerIntrinsic, CompilerKind, CompilerPattern, Error, ErrorKind, Expression, Kind,
    Pattern, Program, Statement, Value,
};

use super::*;
use crate::Code;

pub(super) fn constant_expression(
    value: &Expr,
    expected: Option<&Type>,
    body: Body<'_>,
    scope: Scope<'_>,
    core: &Arc<CoreTypes>,
) -> Result<Value, Diagnostic> {
    let mut model = empty_model(core);
    let resolved = model.resolve_expected(value, expected, body, scope);
    if let Some(error) = model
        .diagnostics
        .iter()
        .find(|diagnostic| !diagnostic.is_warning())
    {
        return Err(error.clone());
    }
    if resolved.is_none() {
        return Err(diagnostic(Error {
            kind: ErrorKind::Unsupported,
            span: expression_span(value),
        }));
    }
    lowering(&model, scope.resolver)
        .expression(value, 0)
        .and_then(|expression| scope.resolver.evaluate_const(expression))
        .map_err(diagnostic)
}

fn lowering<'a>(model: &'a SemanticModel, resolver: &'a dyn Resolver) -> Lowering<'a> {
    let mut calls = HashMap::new();
    for call in model.effects.iter().chain(&model.in_place_effects) {
        calls.entry(call.span.clone()).or_insert(call);
    }
    let mut enumerations = HashMap::new();
    let mut variants = HashMap::new();
    for reference in &model.references {
        match reference.target {
            DefKey::Item(item) if item.kind == ItemKind::Enum => {
                enumerations.insert(reference.span.clone(), item);
            }
            DefKey::Variant { owner, name } => {
                variants.insert(reference.span.end, (reference.span.start, owner, name));
            }
            _ => {}
        }
    }
    Lowering {
        resolver,
        model,
        topic: Cell::new(None),
        calls,
        enumerations,
        variants,
        literal_calls: &model.literal_calls,
        entity_values: &model.entity_values,
        remaining: Cell::new(eval::FUEL_LIMIT),
    }
}

pub(crate) fn check_comptime_body(
    block: &Block,
    model: &SemanticModel,
    info: &FunctionInfo,
    resolver: &dyn Resolver,
    name: &str,
    lookup: &dyn Fn(eval::ProgramKey) -> Result<Arc<Program>, ErrorKind>,
) -> Option<Diagnostic> {
    if model
        .diagnostics
        .iter()
        .any(|diagnostic| !diagnostic.is_warning())
    {
        return None;
    }
    match lowering(model, resolver).block(block, 0) {
        Ok(body) => {
            let parameters = info
                .parameters
                .iter()
                .filter_map(|parameter| parameter.binding.as_ref().map(|binding| binding.text));
            let (helper, span) = eval::link::unavailable_dependency(&body, parameters, lookup)?;
            Some(Code::CallableBody.diagnostic(
                format!("`{helper}` cannot run at compile time as required by `{name}`"),
                span,
            ))
        }
        Err(error) if error.kind == ErrorKind::Unsupported => Some(Code::CallableBody.diagnostic(
            format!("this operation cannot run at compile time as required by `{name}`"),
            error.span,
        )),
        Err(error) => Some(diagnostic(error)),
    }
}

pub(crate) fn compile_literal_body(
    block: &Block,
    model: &SemanticModel,
    info: &FunctionInfo,
    resolver: &dyn Resolver,
) -> Result<Arc<Program>, ErrorKind> {
    let [parameter] = info.parameters.as_slice() else {
        return Err(ErrorKind::InvalidLiteral);
    };
    let parameter = parameter
        .binding
        .as_ref()
        .ok_or(ErrorKind::InvalidLiteral)?;
    if model
        .diagnostics
        .iter()
        .any(|diagnostic| !diagnostic.is_warning())
    {
        return Err(ErrorKind::InvalidLiteral);
    }
    let body = lowering(model, resolver)
        .block(block, 0)
        .map_err(|error| match error.kind {
            ErrorKind::Unsupported => ErrorKind::InvalidLiteral,
            other => other,
        })?;
    Ok(Arc::new(eval::program(
        vec![eval::Parameter {
            name: Some(parameter.text),
            label: None,
            mutable: false,
            default: None,
        }],
        body,
    )))
}

pub(crate) struct AttributeCompilation {
    pub(crate) model: SemanticModel,
    pub(crate) program: Option<Arc<Program>>,
}

pub(super) enum ProgramBody<'a> {
    Block(&'a Block),
    ArgumentRecord(ItemKey),
}

pub(super) fn argument_field(index: usize, binding: Option<Name>) -> Name {
    binding.unwrap_or_else(|| Name::new(&format!("#{index}")))
}

pub(super) fn compile_constant(
    core: &Arc<CoreTypes>,
    file: usize,
    value: &Expr,
    expected: Option<&Type>,
    resolver: &dyn Resolver,
) -> Option<Arc<Program>> {
    let function = empty_function(file);
    let body = Body {
        function: &function,
        parameters: 0,
        initializer_body: false,
        pure: true,
        unreachable: false,
        loop_frame: None,
        lambda: None,
        defer_depth: 0,
    };
    let mut model = empty_model(core);
    let scope = Scope {
        resolver,
        pipe: None,
        refinements: &[],
    };
    model.resolve_expected(value, expected, body, scope)?;
    if model
        .diagnostics
        .iter()
        .any(|diagnostic| !diagnostic.is_warning())
    {
        return None;
    }
    let body = lowering(&model, resolver).expression(value, 0).ok()?;
    Some(Arc::new(eval::program(Vec::new(), body)))
}

pub(super) fn compile_attribute_body(
    core: &Arc<CoreTypes>,
    key: ItemKey,
    declaration: &ast::AttributeDeclaration,
    info: &FunctionInfo,
    resolver: &dyn Resolver,
) -> AttributeCompilation {
    let body = declaration
        .body
        .as_ref()
        .map_or(ProgramBody::ArgumentRecord(key), ProgramBody::Block);
    compile_program(
        core,
        body,
        &declaration.parameters,
        info,
        resolver,
        attribute_diagnostic,
    )
}

pub(super) fn compile_program(
    core: &Arc<CoreTypes>,
    body: ProgramBody<'_>,
    parameters: &[ast::Parameter],
    info: &FunctionInfo,
    resolver: &dyn Resolver,
    unsupported: fn(Error) -> Diagnostic,
) -> AttributeCompilation {
    let caller_phase_defaults = info.phase == ast::CallablePhase::Runtime
        && matches!(info.definition, DefKey::Function(key) if !key.attribute);
    let scope_end = match body {
        ProgramBody::Block(block) => block.span.end,
        ProgramBody::ArgumentRecord(_) => usize::MAX,
    };
    let locals: Vec<_> = parameters
        .iter()
        .zip(&info.parameters)
        .filter_map(|(syntax, parameter)| {
            Some(Local {
                key: parameter.binding_id?,
                name: parameter.binding.as_ref()?.text,
                visible: syntax.span.end..scope_end,
                declaration: 0,
                ty: parameter.ty.clone(),
                kind: if parameter.mutable {
                    BindingKind::Var
                } else {
                    BindingKind::Let
                },
                var_parameter_depth: parameter.mutable.then_some(0),
                let_keyword: None,
                type_annotation: None,
                show_type_hint: false,
            })
        })
        .collect();
    let mut model = match body {
        ProgramBody::Block(block) => infer_declared_body(core, &locals, info, block, resolver),
        ProgramBody::ArgumentRecord(_) => empty_model(core),
    };
    let scope = Scope {
        resolver,
        pipe: None,
        refinements: &[],
    };
    let default_info = info.clone();
    let body_locals = model.locals.len();
    model.locals.extend(locals);
    for (index, parameter) in parameters.iter().enumerate() {
        if let Some(default) = &parameter.default {
            model.check_default(default, &default_info, index, index, scope);
        }
    }
    model.locals.truncate(body_locals);
    let program = if model.diagnostics.iter().all(Diagnostic::is_warning) {
        let lower = lowering(&model, resolver);
        let program = (|| {
            let parameters: Vec<_> = parameters
                .iter()
                .enumerate()
                .map(|(index, parameter)| {
                    let binding = parameter.binding.as_ref().map(|binding| binding.text);
                    if caller_phase_defaults {
                        lower.remaining.set(eval::FUEL_LIMIT);
                    }
                    let default = parameter
                        .default
                        .as_ref()
                        .map(|term| lower.expression(term, 0));
                    let default = match default {
                        Some(Err(error)) if !caller_phase_defaults => return Err(error),
                        Some(Err(error)) => Some(Box::new(Expression {
                            span: error.span,
                            kind: Kind::Extension(CompilerKind::Reject(
                                if error.kind == ErrorKind::Unsupported {
                                    ErrorKind::RuntimeDefault
                                } else {
                                    error.kind
                                },
                            )),
                        })),
                        Some(Ok(expression)) => Some(Box::new(expression)),
                        None => None,
                    };
                    Ok(eval::Parameter {
                        label: info
                            .parameters
                            .get(index)
                            .and_then(|parameter| parameter.label),
                        name: match body {
                            ProgramBody::ArgumentRecord(_) => Some(argument_field(index, binding)),
                            ProgramBody::Block(_) => binding,
                        },
                        mutable: info
                            .parameters
                            .get(index)
                            .is_some_and(|parameter| parameter.mutable),
                        default,
                    })
                })
                .collect::<Result<_, Error>>()?;
            if caller_phase_defaults {
                lower.remaining.set(eval::FUEL_LIMIT);
            }
            let body = match body {
                ProgramBody::Block(block) => lower.block(block, 0)?,
                ProgramBody::ArgumentRecord(key) => Expression {
                    span: 0..0,
                    kind: Kind::Extension(CompilerKind::Record(
                        key,
                        parameters
                            .iter()
                            .filter_map(|parameter| {
                                let name = parameter.name?;
                                Some((
                                    name,
                                    Expression {
                                        span: 0..0,
                                        kind: Kind::Extension(CompilerKind::Local(name, None)),
                                    },
                                ))
                            })
                            .collect(),
                    )),
                },
            };
            Ok(Arc::new(eval::program(parameters, body)))
        })();
        match program {
            Ok(program) => Some(program),
            Err(error) => {
                model.diagnostics.push(unsupported(error));
                None
            }
        }
    } else {
        None
    };
    AttributeCompilation { model, program }
}

pub(super) fn compile_loader_call(
    core: &Arc<CoreTypes>,
    file: usize,
    value: &Expr,
    resolver: &dyn Resolver,
) -> (Result<Expression, Diagnostic>, SemanticModel) {
    let span = expression_span(value);
    let invalid = || {
        Code::LoaderImport.diagnostic(
            "expected a loader call returning a CodeObject",
            span.clone(),
        )
    };
    let function = empty_function(file);
    let body = Body {
        function: &function,
        parameters: 0,
        initializer_body: false,
        pure: true,
        unreachable: false,
        loop_frame: None,
        lambda: None,
        defer_depth: 0,
    };
    let mut model = empty_model(core);
    let scope = Scope {
        resolver,
        pipe: None,
        refinements: &[],
    };
    let actual =
        model.resolve_expected(value, resolver.lang_type(LangItem::CodeObject), body, scope);
    let result = (|| {
        if let Some(error) = model
            .diagnostics
            .iter()
            .find(|diagnostic| !diagnostic.is_warning())
        {
            return Err(error.clone());
        }
        let expression = lowering(&model, resolver)
            .expression(value, 0)
            .map_err(|_| invalid())?;
        if !matches!(&expression.kind, Kind::Extension(CompilerKind::Call{ target, .. }) if resolver.function(*target).phase == ast::CallablePhase::Loader)
            || actual.as_ref() != resolver.lang_type(LangItem::CodeObject)
            || actual.is_none()
        {
            return Err(invalid());
        }
        Ok(expression)
    })();
    (result, model)
}

pub(super) fn attribute_diagnostic(error: Error) -> Diagnostic {
    if matches!(
        error.kind,
        ErrorKind::Unsupported | ErrorKind::InvalidAttribute
    ) {
        return Code::AttributeBody.diagnostic(
            "attribute body must use supported compile-time expressions",
            error.span,
        );
    }
    diagnostic(error)
}

impl SemanticModel {
    pub(super) fn resolve_text_literal(
        &mut self,
        value: &Literal,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let Some(key) = scope.resolver.default_text_literal() else {
            self.report(
                Code::LangItem,
                "missing bundled lang item `default_text_literal`".into(),
                value.span.clone(),
            );
            return None;
        };
        self.check_literal(&value.span, LiteralCall::text(key, value), body, scope)
            .then_some(Type::Builtin(Primitive::String))
    }

    /// A char literal: decode it, then call the bundled `default_char_literal` callable, whose
    /// result type is the literal's type.
    pub(super) fn resolve_char_literal(
        &mut self,
        value: &Literal,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        self.resolve_source_literal(
            value,
            scope.resolver.default_char_literal(),
            "default_char_literal",
            LiteralCall::source(value, Value::CharLiteral(value.text.to_string())),
            body,
            scope,
        )
    }

    /// A byte string: decode it, then call the bundled `default_bytes_literal` callable.
    pub(super) fn resolve_bytes_literal(
        &mut self,
        value: &Literal,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        self.resolve_source_literal(
            value,
            scope.resolver.default_bytes_literal(),
            "default_bytes_literal",
            LiteralCall::source(value, Value::BytesLiteral(value.text.to_string())),
            body,
            scope,
        )
    }

    /// A byte literal, `b'A'`, is a `Byte` (`UInt8`) constant.
    pub(super) fn resolve_byte_literal(&mut self, value: &Literal) -> Option<Type> {
        self.check_literal_token(value)?;
        Some(Type::Builtin(Primitive::UInt8))
    }

    fn resolve_source_literal(
        &mut self,
        value: &Literal,
        key: Option<BodyKey>,
        role: &str,
        call: impl FnOnce(BodyKey) -> LiteralCall,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        self.check_literal_token(value)?;
        let Some(key) = key else {
            self.report(
                Code::LangItem,
                format!("missing bundled lang item `{role}`"),
                value.span.clone(),
            );
            return None;
        };
        let result = scope.resolver.function(key).return_type.clone();
        self.check_literal(&value.span, call(key), body, scope)
            .then_some(result)
            .flatten()
    }

    pub(super) fn resolve_prefixed_text(
        &mut self,
        target: &TypeName,
        value: &Literal,
        span: &Range<usize>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let ty = self.resolve_type(
            target,
            &body.function.type_parameters,
            body.function.type_parameter_owner(),
            scope.resolver,
        )?;
        let bytes = super::super::literals::LiteralForm::of(&value.text)
            .is_some_and(|form| !form.is_text());
        let input = scope.resolver.lang_type(if bytes {
            LangItem::BytesLiteral
        } else {
            LangItem::TextLiteral
        });
        let candidates: Vec<_> = method_owner(Some(&ty))
            .into_iter()
            .flat_map(|owner| scope.resolver.prefixed_text_literals(owner))
            .filter(|&key| {
                let function = scope.resolver.function(key);
                super::super::inference::matches_literal_result(function, &ty)
                    && matches!(function.parameters.as_slice(), [parameter]
                        if input.is_some() && parameter.ty.as_ref() == input)
            })
            .collect();
        // Without a literal callable, a `FromInterpolation` target builds plain text at run time
        // through `begin`, one `append_literal` and `finish`.
        if candidates.is_empty()
            && !bytes
            && let Some(Type::Trait(role)) = scope.resolver.lang_type(LangItem::FromInterpolation)
        {
            let role = role.key;
            if scope
                .resolver
                .trait_implementations(&ty)
                .iter()
                .any(|conformance| conformance.trait_type.key == role)
            {
                return Some(ty);
            }
        }
        let [key] = candidates.as_slice() else {
            let message = if candidates.is_empty() {
                format!("no visible text literal callable returns `{ty}`")
            } else {
                format!("more than one text literal callable returns `{ty}`")
            };
            self.report(Code::UnknownLiteral, message, target.span.clone());
            return None;
        };
        let call = if bytes {
            LiteralCall::source(value, Value::BytesLiteral(value.text.to_string()))(*key)
        } else {
            LiteralCall::text(*key, value)
        };
        self.check_literal(span, call, body, scope).then_some(ty)
    }

    pub(super) fn resolve_typed_literal(
        &mut self,
        target: &Text,
        types: Option<&[TypeName]>,
        arguments: &[Argument],
        span: &Range<usize>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let mut targets = scope.resolver.literal_targets(target.text);
        if targets.is_empty()
            && let Some(info) = self.core.info(target.text.as_str())
            && let Some(key) = scope.resolver.numeric_literal(info.primitive)
        {
            targets.push(key);
        }
        let [key] = targets.as_slice() else {
            let message = if targets.is_empty() {
                format!("no visible literal callable named `{}`", target.text)
            } else {
                format!("literal callable `{}` is ambiguous", target.text)
            };
            self.report(Code::UnknownLiteral, message, target.span.clone());
            return None;
        };
        let function = scope.resolver.function(*key);
        let numeric = function.role == Some(CallableRole::NumericLiteral);
        let binding = match arguments {
            [
                Argument {
                    label: None,
                    value: Some(token),
                    ..
                },
            ] => {
                let binding = bind_literal_source(scope.resolver, function, token);
                if numeric && binding.is_none() && matches!(token, Expr::Float(_)) {
                    self.report(
                        Code::NumericLiteral,
                        format!("`{}` requires an integer literal", target.text),
                        expression_span(token),
                    );
                    return None;
                }
                binding.map(|binding| (binding, expression_span(token)))
            }
            _ => None,
        };
        let Some((binding, input_span)) = binding else {
            let interpolated = matches!(
                arguments,
                [Argument { value: Some(Expr::Block(block)), .. }] if block.is_interpolation()
            );
            let message = if interpolated {
                format!(
                    "a literal callable receives source text at compile time and cannot take `\\(...)`; write `{0} \"...\"` when `{0}` implements `FromInterpolation`",
                    function
                        .return_type
                        .as_ref()
                        .map_or_else(|| "T".to_owned(), ToString::to_string)
                )
            } else {
                "this literal callable needs one unlabeled source token of its declared input type"
                    .into()
            };
            self.report(Code::LiteralArgument, message, span.clone());
            return None;
        };
        let types = types.unwrap_or_default();
        if types.len() != function.type_parameters.len() {
            self.report(
                Code::LiteralArgument,
                format!(
                    "expected {} literal type arguments, found {}",
                    function.type_parameters.len(),
                    types.len()
                ),
                target.span.clone(),
            );
            return None;
        }
        let types = types
            .iter()
            .map(|ty| {
                self.resolve_type(
                    ty,
                    &body.function.type_parameters,
                    body.function.type_parameter_owner(),
                    scope.resolver,
                )
                .map(Some)
            })
            .collect::<Option<Vec<_>>>()?;
        let returned = function.return_type.as_ref()?.substitute(&types)?;
        if !numeric {
            self.references.push(Reference {
                span: target.span.clone(),
                target: function.definition,
                kind: SymbolKind::Function,
            });
        }
        let call = LiteralCall {
            key: *key,
            text_span: matches!(binding, Value::TextLiteral(_)).then_some(input_span.clone()),
            input: binding,
            numeric: numeric.then_some((target.text, input_span)),
        };
        self.check_literal(span, call, body, scope)
            .then_some(returned)
    }

    pub(super) fn resolve_default_numeric_literal(
        &mut self,
        name: Name,
        primitive: Primitive,
        value: &Literal,
        fractional: bool,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let key = scope.resolver.numeric_literal(primitive)?;
        let token = if fractional {
            Expr::Float(value.clone())
        } else {
            Expr::Integer(value.clone())
        };
        let input = bind_literal_source(scope.resolver, scope.resolver.function(key), &token)?;
        let call = LiteralCall {
            key,
            input,
            numeric: Some((name, value.span.clone())),
            text_span: None,
        };
        self.check_literal(&value.span, call, body, scope)
            .then_some(Type::Builtin(primitive))
    }

    fn check_literal(
        &mut self,
        span: &Range<usize>,
        call: LiteralCall,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> bool {
        let checked = if body.function.phase == ast::CallablePhase::Runtime
            && let Some(Err(error)) = scope
                .resolver
                .evaluate_literal(call.expression(span.clone()))
        {
            self.diagnostics.push(call.diagnostic(error));
            false
        } else {
            true
        };
        self.literal_calls.insert(span.clone(), call);
        checked
    }

    /// File-level expressions have their types checked while building scope. Evaluate their
    /// literals after scope is available so callable bodies can resolve against it.
    pub(crate) fn scoped_literal_diagnostics(
        &self,
        evaluate: &eval::Evaluate<'_>,
    ) -> impl Iterator<Item = Diagnostic> {
        self.literal_calls.iter().filter_map(move |(span, call)| {
            evaluate(call.expression(span.clone()))
                .err()
                .map(|error| call.diagnostic(error))
        })
    }
}

fn bind_literal_source(
    resolver: &dyn Resolver,
    function: &FunctionInfo,
    token: &Expr,
) -> Option<Value> {
    let [parameter] = function.parameters.as_slice() else {
        return None;
    };
    let ty = parameter.ty.as_ref()?;
    if parameter.label.is_some() {
        return None;
    }
    Some(match token {
        Expr::String(source) if resolver.lang_type(LangItem::TextLiteral) == Some(ty) => {
            Value::TextLiteral(source.text.to_string())
        }
        Expr::Char(source) if resolver.lang_type(LangItem::CharLiteral) == Some(ty) => {
            Value::CharLiteral(source.text.to_string())
        }
        Expr::Bytes(source) if resolver.lang_type(LangItem::BytesLiteral) == Some(ty) => {
            Value::BytesLiteral(source.text.to_string())
        }
        Expr::Integer(source) if resolver.lang_type(LangItem::IntegerLiteral) == Some(ty) => {
            Value::IntegerLiteral(source.text.to_string())
        }
        Expr::Integer(source) | Expr::Float(source)
            if resolver.lang_type(LangItem::NumberLiteral) == Some(ty) =>
        {
            Value::NumberLiteral(source.text.to_string())
        }
        _ => return None,
    })
}

#[derive(Clone)]
pub(in crate::semantic) struct LiteralCall {
    key: BodyKey,
    input: Value,
    numeric: Option<(Name, Range<usize>)>,
    text_span: Option<Range<usize>>,
}

impl LiteralCall {
    fn text(key: BodyKey, value: &Literal) -> Self {
        Self {
            key,
            input: Value::TextLiteral(value.text.to_string()),
            numeric: None,
            text_span: Some(value.span.clone()),
        }
    }

    /// A call of a char or bytes literal callable on the token `value`.
    fn source(value: &Literal, input: Value) -> impl FnOnce(BodyKey) -> Self {
        let span = value.span.clone();
        move |key| Self {
            key,
            input,
            numeric: None,
            text_span: Some(span),
        }
    }

    pub(in crate::semantic) fn expression(&self, span: Range<usize>) -> Expression {
        Expression {
            span,
            kind: Kind::Extension(CompilerKind::Literal(self.key, self.input.clone())),
        }
    }

    fn diagnostic(&self, error: Error) -> Diagnostic {
        if matches!(error.kind, ErrorKind::MalformedText)
            && let Some(span) = &self.text_span
            && let Value::TextLiteral(source)
            | Value::CharLiteral(source)
            | Value::BytesLiteral(source) = &self.input
            && let Some(error) = super::super::literals::literal_error(source)
        {
            return error.code.diagnostic(
                error.message,
                span.start + error.range.start..span.start + error.range.end,
            );
        }
        if let Some((target, span)) = &self.numeric {
            let message = match error.kind {
                ErrorKind::Thrown { .. } | ErrorKind::ThrownRange(..) | ErrorKind::Overflow => {
                    Some(format!("numeric literal is out of range for `{target}`"))
                }
                ErrorKind::NonDecimal => Some(format!("`{target}` requires decimal input")),
                _ => None,
            };
            if let Some(message) = message {
                return Code::NumericLiteral.diagnostic(message, span.clone());
            }
        }
        let thrown = matches!(
            error.kind,
            ErrorKind::Thrown { .. } | ErrorKind::ThrownRange(..)
        );
        let mut diagnostic = diagnostic(error);
        if thrown {
            diagnostic.code = Code::LiteralThrown.as_str();
        }
        diagnostic
    }
}

pub(crate) fn diagnostic(Error { kind, span }: Error) -> Diagnostic {
    let (code, message) = match kind {
        ErrorKind::Unsupported => (
            Code::AnnotationNonConstantArgument,
            "attribute arguments must be compile-time constants".to_owned(),
        ),
        ErrorKind::FuelLimit => (
            Code::EvalLimit,
            "compile-time expression exhausted its execution budget".into(),
        ),
        ErrorKind::DepthLimit => (
            Code::EvalLimit,
            "compile-time expression exceeded its nesting limit".into(),
        ),
        ErrorKind::ValueLimit => (
            Code::EvalLimit,
            "compile-time expression exceeded its value size limit".into(),
        ),
        ErrorKind::Overflow => (
            Code::EvalArithmetic,
            "integer overflow during compile-time evaluation".into(),
        ),
        ErrorKind::DivideByZero => (
            Code::EvalArithmetic,
            "division by zero during compile-time evaluation".into(),
        ),
        ErrorKind::NonDecimal => (
            Code::NumericLiteral,
            "a floating-point literal requires decimal input".into(),
        ),
        ErrorKind::MalformedText => (
            Code::EvalMalformedText,
            "cannot decode the string literal".into(),
        ),
        ErrorKind::InvalidLiteral => (
            Code::LiteralBody,
            "the literal callable has no valid compile-time body".into(),
        ),
        ErrorKind::InvalidAttribute => (
            Code::AttributeBody,
            "the attribute has no valid compile-time body".into(),
        ),
        ErrorKind::InvalidCallable => (
            Code::CallableBody,
            "the callable has no valid compile-time body".into(),
        ),
        ErrorKind::RuntimeDefault => (
            Code::CallableBody,
            "the omitted argument has a runtime-only default; supply a compile-time value".into(),
        ),
        ErrorKind::MissingResource(name) => (
            Code::MissingResource,
            format!("the session did not supply resource `{name}`"),
        ),
        ErrorKind::InvalidReflection => (
            Code::ReflectionTarget,
            "reflection requires a concrete type of the requested kind".into(),
        ),
        ErrorKind::ReflectionCycle => (
            eval::REFLECTION_CYCLE_DIAGNOSTIC,
            "attribute reflection depends on its own result".into(),
        ),
        ErrorKind::ThrownRange(message, ..) => (
            Code::EvalThrown,
            format!("compile-time expression threw: {message}"),
        ),
        ErrorKind::Thrown { message, .. } => (
            Code::EvalThrown,
            message.map_or_else(
                || "compile-time expression threw".into(),
                |message| format!("compile-time expression threw: {message}"),
            ),
        ),
    };
    code.diagnostic(message, span)
}

struct Lowering<'a> {
    resolver: &'a dyn Resolver,
    model: &'a SemanticModel,
    topic: Cell<Option<Name>>,
    calls: HashMap<Range<usize>, &'a super::super::effects::Effect>,
    enumerations: HashMap<Range<usize>, ItemKey>,
    variants: HashMap<usize, (usize, ItemKey, Name)>,
    literal_calls: &'a HashMap<Range<usize>, LiteralCall>,
    entity_values: &'a HashMap<Range<usize>, Value>,
    remaining: Cell<u32>,
}

struct CompilerStructure<'a, 'b> {
    lower: &'a Lowering<'b>,
    depth: u16,
}

impl crate::semantic::hir_lower::StructuralLowering for CompilerStructure<'_, '_> {
    type ExpressionExtension = CompilerKind;
    type PatternExtension = CompilerPattern;
    type Error = Error;

    fn expression(&mut self, expression: &Expr) -> Result<Expression, Error> {
        self.lower.expression(expression, self.depth)
    }

    fn block(&mut self, block: &Block) -> Result<Expression, Error> {
        self.lower.block(block, self.depth)
    }

    fn statement(
        &mut self,
        statement: &ast::Statement,
        block_span: Range<usize>,
    ) -> Result<Statement, Error> {
        if let Some(statement) = crate::semantic::hir_lower::lower_statement_structure(
            statement,
            block_span.clone(),
            self,
        )? {
            return Ok(statement);
        }
        match statement {
            ast::Statement::For(loop_) if loop_.label.is_none() => {
                let pattern = loop_
                    .pattern
                    .as_ref()
                    .ok_or_else(|| self.unsupported(block_span.clone(), "loop pattern"))?;
                let iterable = loop_
                    .iterable
                    .as_ref()
                    .ok_or_else(|| self.unsupported(block_span, "loop iterable"))?;
                Ok(Statement::For {
                    pattern: self.pattern(pattern)?,
                    iterable: self.expression(iterable)?,
                    iterator: None,
                    body: self.lower.block(&loop_.body, self.depth + 1)?,
                })
            }
            _ => Err(self.unsupported(block_span, "statement")),
        }
    }

    fn pattern(&mut self, pattern: &ast::Pattern) -> Result<Pattern, Error> {
        self.lower.pattern(pattern, self.depth)
    }

    fn static_invocation(
        &mut self,
        target: BodyKey,
        arguments: Vec<Expression>,
        span: Range<usize>,
    ) -> Result<Expression, Error> {
        let function = self.lower.resolver.function(target);
        let kind = if let Some(intrinsic) = function.const_intrinsic {
            if intrinsic.reflection().is_some() {
                return Err(self.unsupported(span, "partial application of compiler reflection"));
            }
            eval::invoke(intrinsic, arguments)
        } else if self.lower.resolver.compile_time_callable(function) {
            Kind::Extension(CompilerKind::Call {
                target,
                parameter_count: function.parameters.len(),
                arguments: arguments
                    .into_iter()
                    .enumerate()
                    .filter(|(_, argument)| {
                        !matches!(
                            argument.kind,
                            Kind::Literal(nieve_ir::hir::HirLiteral::Omitted)
                        )
                    })
                    .collect(),
            })
        } else {
            return Err(self.unsupported(span, "partial application of runtime-only callable"));
        };
        Ok(Expression { span, kind })
    }

    fn model(&self) -> &SemanticModel {
        self.lower.model
    }

    fn topic(&self) -> Option<Name> {
        self.lower.topic.get()
    }

    fn replace_topic(&mut self, topic: Option<Name>) -> Option<Name> {
        self.lower.topic.replace(topic)
    }

    fn unsupported(&self, span: Range<usize>, _: &'static str) -> Error {
        Error {
            kind: ErrorKind::Unsupported,
            span,
        }
    }
}

impl Lowering<'_> {
    fn consume(&self, span: &Range<usize>) -> Result<(), Error> {
        let remaining = self.remaining.get().checked_sub(1).ok_or_else(|| Error {
            kind: ErrorKind::FuelLimit,
            span: span.clone(),
        })?;
        self.remaining.set(remaining);
        Ok(())
    }

    fn expression(&self, term: &Expr, depth: u16) -> Result<Expression, Error> {
        let span = expression_span(term);
        self.consume(&span)?;
        let unsupported = || Error {
            kind: ErrorKind::Unsupported,
            span: span.clone(),
        };
        if depth >= eval::DEPTH_LIMIT {
            return Err(Error {
                kind: ErrorKind::DepthLimit,
                span,
            });
        }
        let next = depth + 1;
        let lower = |expression| self.expression(expression, next);
        if let Some(call) = self.literal_calls.get(&span) {
            return Ok(call.expression(span));
        }
        if let Some(value) = self.entity_values.get(&span) {
            return Ok(Expression {
                span,
                kind: Kind::Extension(CompilerKind::Value(value.clone())),
            });
        }
        if let Expr::Block(block) = term
            && self.model.lambda_bodies.contains(&block.span)
        {
            return Ok(Expression {
                span,
                kind: self.lambda(&[], block, next)?,
            });
        }
        if let Some(result) = crate::semantic::hir_lower::lower_structure(
            term,
            &mut CompilerStructure {
                lower: self,
                depth: next,
            },
        )? {
            return Ok(result);
        }
        let kind = match term {
            Expr::Lambda {
                parameters, body, ..
            } => self.lambda(parameters, body, next)?,
            Expr::Dollar {
                kind: ast::DollarKind::Implicit(index),
                ..
            } => Kind::Extension(CompilerKind::Local(Name::new(&format!("${index}")), None)),
            Expr::Name(name) => {
                if let Some((owner, variant)) = self.enum_value(name) {
                    if let Some(shape) = self
                        .model
                        .callable_values
                        .iter()
                        .rev()
                        .find(|value| value.span == span)
                    {
                        let parameters: Vec<_> = (0..shape.labels.len())
                            .map(|slot| Name::new(&format!("%variant{}:{slot}", span.start)))
                            .collect();
                        let fields = shape
                            .labels
                            .iter()
                            .copied()
                            .zip(parameters.iter().map(|name| Expression {
                                span: span.clone(),
                                kind: Kind::Local(*name),
                            }))
                            .collect();
                        Kind::Lambda {
                            body: Box::new(Expression {
                                span: span.clone(),
                                kind: Kind::Extension(CompilerKind::Variant(
                                    owner, variant, fields,
                                )),
                            }),
                            parameters,
                            captures: Vec::new(),
                        }
                    } else {
                        Kind::Extension(CompilerKind::Variant(owner, variant, Vec::new()))
                    }
                } else if let Some(DefKey::Function(key)) = self
                    .model
                    .references
                    .iter()
                    .find(|reference| reference.span == name.span)
                    .map(|reference| reference.target)
                    && (name.text.as_str().rsplit("::").next() == Some(key.name.as_str())
                        || self
                            .model
                            .callable_values
                            .iter()
                            .any(|value| value.span == name.span))
                {
                    let target = BodyKey::Function(key);
                    let function = self.resolver.function(target);
                    if function
                        .parameters
                        .iter()
                        .any(|parameter| parameter.mutable)
                        || !self.resolver.compile_time_callable(function)
                    {
                        return Err(unsupported());
                    }
                    if let Some(intrinsic) = function.const_intrinsic {
                        if intrinsic.reflection().is_some() {
                            return Err(unsupported());
                        }
                        let parameters: Vec<_> = (0..function.parameters.len())
                            .map(|slot| Name::new(&format!("%intrinsic{}:{slot}", span.start)))
                            .collect();
                        let arguments = parameters
                            .iter()
                            .map(|name| Expression {
                                span: span.clone(),
                                kind: Kind::Local(*name),
                            })
                            .collect();
                        Kind::Lambda {
                            parameters,
                            captures: Vec::new(),
                            body: Box::new(Expression {
                                span: span.clone(),
                                kind: eval::invoke(intrinsic, arguments),
                            }),
                        }
                    } else {
                        Kind::Extension(CompilerKind::Function(target, function.parameters.len()))
                    }
                } else {
                    Kind::Extension(CompilerKind::Local(
                        name.text,
                        self.resolver
                            .constant(name.text)
                            .or_else(|| self.resolver.pattern_constant(name.text))
                            .map(|(key, _)| *key),
                    ))
                }
            }
            Expr::Call {
                callee: Some(callee),
                arguments,
                ..
            } => {
                if let Expr::Name(name) = callee.as_ref()
                    && let Some((owner, variant)) = self.enum_value(name)
                {
                    let fields = self.arguments(arguments, next, &span)?;
                    return Ok(Expression {
                        span,
                        kind: Kind::Extension(CompilerKind::Variant(owner, variant, fields)),
                    });
                }
                if self
                    .calls
                    .get(&span)
                    .is_some_and(|call| call.target.value_errors.is_some())
                    || matches!(callee.as_ref(), Expr::Lambda { .. })
                    || matches!(callee.as_ref(), Expr::Block(block)
                        if self.model.lambda_bodies.contains(&block.span))
                {
                    let name = Name::new(&format!("%callee{}", span.start));
                    let value = lower(callee)?;
                    let arguments = arguments
                        .iter()
                        .map(|argument| {
                            if argument.label.is_some() {
                                return Err(unsupported());
                            }
                            lower(argument.value.as_ref().ok_or_else(unsupported)?)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    return Ok(Expression {
                        span: span.clone(),
                        kind: Kind::Block {
                            statements: vec![Statement::Bind {
                                name,
                                mutable: false,
                                value,
                            }],
                            tail: Some(Box::new(Expression {
                                span: span.clone(),
                                kind: Kind::Call {
                                    target: nieve_ir::hir::HirCallTarget::Dynamic(name),
                                    arguments,
                                    effects: Vec::new(),
                                },
                            })),
                        },
                    });
                }
                let target = self
                    .calls
                    .get(&span)
                    .filter(|call| call.target.value_errors.is_none())
                    .ok_or_else(unsupported)?;
                let function = self.resolver.function(target.target.id);
                if let DefKey::Item(owner) = function.definition
                    && owner.kind == ItemKind::Struct
                    && function.parameters.len() == arguments.len()
                {
                    let fields = self
                        .arguments(arguments, next, &span)?
                        .into_iter()
                        .map(|(label, term)| Ok((label.ok_or_else(unsupported)?, term)))
                        .collect::<Result<_, _>>()?;
                    Kind::Extension(CompilerKind::Record(owner, fields))
                } else if function.const_intrinsic.is_none()
                    && self.resolver.compile_time_callable(function)
                {
                    // A method call passes its receiver as the `self` parameter.
                    let receiver = match callee.as_ref() {
                        Expr::Field { base, .. } if has_receiver(function) => Some(base.as_ref()),
                        _ => None,
                    };
                    let offset = usize::from(receiver.is_some());
                    let slots = slots_for_parameters(arguments, &function.parameters[offset..])
                        .ok_or_else(unsupported)?;
                    let mut bound = Vec::with_capacity(arguments.len() + offset);
                    let mut writes = Vec::new();
                    if let Some(receiver) = receiver {
                        if function.parameters[0].mutable {
                            writes.push((0, place(receiver).ok_or_else(unsupported)?));
                        }
                        bound.push((0, lower(receiver)?));
                    }
                    for (&slot, argument) in slots.iter().zip(arguments) {
                        let slot = slot + offset;
                        let source = argument.value.as_ref().ok_or_else(unsupported)?;
                        if matches!(source, Expr::DefaultArgument(_)) {
                            continue;
                        }
                        if function.parameters[slot].mutable {
                            writes.push((slot, place(source).ok_or_else(unsupported)?));
                        }
                        bound.push((slot, lower(source)?));
                    }
                    let call = Kind::Extension(CompilerKind::Call {
                        target: target.target.id,
                        parameter_count: function.parameters.len(),
                        arguments: bound,
                    });
                    if writes.is_empty() {
                        call
                    } else {
                        Kind::Extension(CompilerKind::WriteBack {
                            call: Box::new(Expression {
                                span: span.clone(),
                                kind: call,
                            }),
                            writes,
                        })
                    }
                } else {
                    let intrinsic = function.const_intrinsic.ok_or_else(unsupported)?;
                    if function.effect_clause.as_ref().is_some_and(|effects| {
                        effects.may_suspend() || !effects.projections.is_empty()
                    }) {
                        return Err(unsupported());
                    }
                    if let Some(request) = intrinsic.reflection() {
                        let [Some(ty)] = target.target.substitutions.as_slice() else {
                            return Err(unsupported());
                        };
                        let item = match (request, arguments.as_slice()) {
                            (eval::Reflection::Attributes, [argument]) => Some(Box::new(lower(
                                argument.value.as_ref().ok_or_else(unsupported)?,
                            )?)),
                            (_, []) if request != eval::Reflection::Attributes => None,
                            _ => return Err(unsupported()),
                        };
                        return Ok(Expression {
                            span,
                            kind: Kind::Extension(CompilerKind::Reflect {
                                request,
                                ty: ty.clone(),
                                item,
                                from: self.resolver.source_file(),
                            }),
                        });
                    }
                    let receiver = if function.parameters.len() == arguments.len() + 1
                        && let Expr::Field { base, .. } = callee.as_ref()
                    {
                        Some(base.as_ref())
                    } else {
                        None
                    };
                    let mutated = receiver.filter(|_| {
                        function
                            .parameters
                            .first()
                            .is_some_and(|first| first.mutable)
                    });
                    let arguments = receiver
                        .into_iter()
                        .map(lower)
                        .chain(arguments.iter().map(|argument| {
                            let source = argument.value.as_ref().ok_or_else(unsupported)?;
                            lower(source)
                        }))
                        .collect::<Result<_, _>>()?;
                    if let Some(receiver) = mutated {
                        place(receiver).ok_or_else(unsupported)?;
                    }
                    eval::invoke(intrinsic, arguments)
                }
            }
            // A unit shorthand chosen while picking an overload, such as `.Hex` in a hole, may
            // have no recorded reference; its name is enough for the intrinsics that read it.
            Expr::VariantShorthand {
                name,
                arguments: None,
                ..
            } if self.enum_value(name).is_none() && !self.variants.contains_key(&name.span.end) => {
                Kind::Extension(CompilerKind::Value(Value::Variant {
                    name: Name::new(name.text.as_str().trim_start_matches('.')),
                    arguments: Vec::new(),
                }))
            }
            Expr::VariantShorthand {
                name, arguments, ..
            } => {
                let (owner, variant) = self
                    .enum_value(name)
                    .or_else(|| {
                        // A shorthand such as `.Hex` records a variant reference instead.
                        self.variants
                            .get(&name.span.end)
                            .filter(|(start, _, _)| *start >= span.start)
                            .map(|&(_, owner, name)| (owner, name))
                    })
                    .ok_or_else(unsupported)?;
                Kind::Extension(CompilerKind::Variant(
                    owner,
                    variant,
                    self.arguments(arguments.as_deref().unwrap_or_default(), next, &span)?,
                ))
            }
            Expr::Integer(_)
            | Expr::Float(_)
            | Expr::Boolean(_)
            | Expr::Unit(_)
            | Expr::Byte(_) => Kind::Extension(CompilerKind::Value(
                Value::read(term, &|_| None).map_err(|_| unsupported())?,
            )),
            _ => return Err(unsupported()),
        };
        Ok(Expression { span, kind })
    }

    fn lambda(
        &self,
        parameters: &[ast::Parameter],
        body: &Block,
        depth: u16,
    ) -> Result<Kind, Error> {
        let unsupported = || Error {
            kind: ErrorKind::Unsupported,
            span: body.span.clone(),
        };
        if self.model.crossed_lambdas.contains(&body.span.start) {
            return Err(unsupported());
        }
        let referenced = |key| {
            self.model.references.iter().any(|reference| {
                reference.target == key
                    && body.span.contains(&reference.span.start)
                    && self.model.reference_is_reachable(reference.span.start)
            })
        };
        let mut captures = Vec::new();
        for local in &self.model.locals {
            if local.visible.start < body.span.start && referenced(local.key) {
                if local.kind == BindingKind::Var {
                    return Err(unsupported());
                }
                if !captures.contains(&local.name) {
                    captures.push(local.name);
                }
            }
        }
        for reference in &self.model.references {
            if let DefKey::Parameter { owner, index } = reference.target
                && body.span.contains(&reference.span.start)
                && self.model.reference_is_reachable(reference.span.start)
            {
                let parameter = &self.resolver.function(BodyKey::Function(owner)).parameters[index];
                if parameter.mutable {
                    return Err(unsupported());
                }
                if let Some(binding) = &parameter.binding
                    && !captures.contains(&binding.text)
                {
                    captures.push(binding.text);
                }
            }
        }
        let parameters = if parameters.is_empty() {
            let locals = self.model.locals.iter().filter(|local| {
                local.visible.start == body.span.start && local.name.as_str().starts_with('$')
            });
            if locals.clone().any(|local| local.kind == BindingKind::Var) {
                return Err(unsupported());
            }
            locals.map(|local| local.name).collect()
        } else {
            if parameters.iter().any(|parameter| parameter.mutable) {
                return Err(unsupported());
            }
            parameters
                .iter()
                .enumerate()
                .map(|(index, parameter)| {
                    parameter
                        .binding
                        .as_ref()
                        .map_or_else(|| Name::new(&format!("%unused{index}")), |name| name.text)
                })
                .collect()
        };
        Ok(Kind::Lambda {
            parameters,
            captures,
            body: Box::new(self.block(body, depth)?),
        })
    }

    fn enum_value(&self, value: &Text) -> Option<(ItemKey, Name)> {
        if let Some(&(start, owner, name)) = self.variants.get(&value.span.end)
            && start >= value.span.start
            && value.text.as_str().rsplit("::").next() == Some(name.as_str())
        {
            return Some((owner, name));
        }
        let &owner = self.enumerations.get(&value.span)?;
        let name = value.text.as_str().rsplit("::").next()?;
        Some((owner, Name::new(name)))
    }

    fn arguments(
        &self,
        arguments: &[Argument],
        depth: u16,
        span: &Range<usize>,
    ) -> Result<Vec<(Option<Name>, Expression)>, Error> {
        arguments
            .iter()
            .map(|argument| {
                let value = argument.value.as_ref().ok_or_else(|| Error {
                    kind: ErrorKind::Unsupported,
                    span: span.clone(),
                })?;
                Ok((
                    argument.label.as_ref().map(|label| label.text),
                    self.expression(value, depth)?,
                ))
            })
            .collect()
    }

    fn block(&self, block: &Block, depth: u16) -> Result<Expression, Error> {
        crate::semantic::hir_lower::lower_block_structure(
            block,
            &mut CompilerStructure { lower: self, depth },
        )
    }

    fn pattern(&self, value: &ast::Pattern, depth: u16) -> Result<eval::Pattern, Error> {
        self.consume(&value.span)?;
        use ast::PatternKind;
        use eval::Pattern;
        let error = |kind| Error {
            kind,
            span: value.span.clone(),
        };
        if depth >= eval::DEPTH_LIMIT {
            return Err(error(ErrorKind::DepthLimit));
        }
        let lowered = match &value.kind {
            PatternKind::Wildcard => Pattern::Wildcard,
            PatternKind::Bind(name) => Pattern::Bind(name.text),
            PatternKind::Boolean(value) => {
                Pattern::Extension(CompilerPattern::Literal(Value::Boolean(*value)))
            }
            PatternKind::Unit => Pattern::Extension(CompilerPattern::Literal(Value::Unit)),
            PatternKind::Integer(literal) => {
                let term = Expr::Integer(literal.clone());
                Pattern::Extension(CompilerPattern::Literal(
                    Value::read(&term, &|_| None).map_err(|_| error(ErrorKind::Unsupported))?,
                ))
            }
            PatternKind::String(literal) => {
                Pattern::Extension(CompilerPattern::Literal(Value::String(
                    super::super::literals::string_value(&literal.text)
                        .ok_or_else(|| error(ErrorKind::Unsupported))?,
                )))
            }
            PatternKind::Constructor {
                name,
                arguments,
                rest,
                ..
            } => {
                let (owner, name) = self
                    .variants
                    .get(&name.span.end)
                    .filter(|(start, _, _)| *start >= name.span.start)
                    .map(|&(_, owner, name)| (owner, name))
                    .or_else(|| {
                        self.model.references.iter().find_map(|reference| {
                            if reference.span == name.span
                                && let DefKey::Item(owner) = reference.target
                                && owner.kind == ItemKind::Struct
                            {
                                Some((owner, owner.name))
                            } else {
                                None
                            }
                        })
                    })
                    .ok_or_else(|| error(ErrorKind::Unsupported))?;
                Pattern::Extension(CompilerPattern::Variant {
                    owner,
                    name,
                    rest: *rest,
                    fields: arguments
                        .iter()
                        .flatten()
                        .map(|argument| {
                            let subpattern = argument
                                .pattern
                                .as_ref()
                                .ok_or_else(|| error(ErrorKind::Unsupported))?;
                            Ok((
                                argument.label.as_ref().map(|label| label.text),
                                self.pattern(subpattern, depth + 1)?,
                            ))
                        })
                        .collect::<Result<_, _>>()?,
                })
            }
            _ => return Err(error(ErrorKind::Unsupported)),
        };
        Ok(match &value.alias {
            Some(alias) => Pattern::Alias(alias.text, Box::new(lowered)),
            None => lowered,
        })
    }
}

/// Whether a callable's first parameter is the `self` receiver.
fn has_receiver(function: &FunctionInfo) -> bool {
    function
        .parameters
        .first()
        .and_then(|parameter| parameter.binding.as_ref())
        .is_some_and(|binding| binding.text.as_str() == "self")
}

/// The local or field path that a `var` argument names, through `&`.
fn place(expression: &Expr) -> Option<eval::Place> {
    crate::semantic::hir_lower::lower_place(expression)
}
