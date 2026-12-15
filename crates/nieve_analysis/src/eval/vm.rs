//! Project verified compile-time programs onto the same HIR and VM used by runtime callers.

use std::{collections::HashMap, ops::Range, sync::Arc};

use nieve_base::Name;
use nieve_ir::execution::{CallableKey, Host, RunError, RunLimits, RunValue};
use nieve_ir::hir::{
    HirCallTarget, HirExpr, HirExprKind, HirFunction, HirLiteral, HirMatchArm, HirParam,
    HirPattern, HirPatternField, HirPlace, HirStmt,
};
use nieve_vm::{ExecutionServices, RunEnvironment, ScalarObject};

use super::intrinsic::signed_int64;
use super::{
    DEPTH_LIMIT, Error, ErrorKind, Expression, FUEL_LIMIT, Intrinsic, Kind, Program, ProgramKey,
};
use super::{
    InspectType, Pattern, Place, ReadResource, Reflection, Statement, Value, text_intrinsics,
};
use crate::semantic::{DefKey, ItemKey, Type};

struct CompilerHost;

impl Host for CompilerHost {
    fn call(&mut self, key: &CallableKey, _: Vec<RunValue>) -> Result<RunValue, String> {
        Err(format!(
            "runtime host call unavailable at compile time: {}",
            key.name
        ))
    }
}

pub(crate) fn evaluate(
    expression: &Expression,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    resource: &ReadResource<'_>,
    inspect_type: &InspectType<'_>,
) -> Option<Result<Value, Error>> {
    // A literal whose decoder did not pass checking has no guest program to run.
    let literal_program = match &expression.kind {
        Kind::Literal(key, _) => match program(ProgramKey::Literal(*key)) {
            Ok(body) => Some((ProgramKey::Literal(*key), body)),
            Err(kind) => {
                return Some(Err(Error {
                    kind,
                    span: expression.span.clone(),
                }));
            }
        },
        _ => None,
    };
    let program = |key| match &literal_program {
        Some((literal, body)) if *literal == key => Ok(Arc::clone(body)),
        _ => program(key),
    };
    let mut lower = Lowering::new(&program);
    let entry = Name::new("comptime");
    let Some(body) = lower.expression(expression, &mut HashMap::new(), 0) else {
        return lower.projection_error.map(Err);
    };
    lower.functions.insert(0, function(entry, Vec::new(), body));
    let compiled =
        nieve_vm::compile_functions(&lower.functions, text_intrinsics::is_text_intrinsic).ok()?;
    let mut values = lower.values;
    let mut query_failure = None;
    let mut arithmetic_span = None;
    let mut query = |site: usize, arguments: Vec<RunValue>| {
        let unavailable = || RunError::Failed("compile-time query failed".into());
        let arguments = arguments
            .into_iter()
            .map(|arg| values.decode(arg))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(unavailable)?;
        let site = lower.queries.get(site).ok_or_else(unavailable)?;
        let result = match &site.query {
            Query::Reject(kind) | Query::UnavailableCall(kind, _) => Err(kind.clone()),
            Query::Intrinsic(intrinsic) => intrinsic.execute(arguments, resource),
            Query::ArithmeticSite => {
                arithmetic_span = Some(site.span.clone());
                Ok(Value::Unit)
            }
            Query::Reflect { request, ty, from } => {
                let item = match arguments.as_slice() {
                    [] => None,
                    [item] => Some(item),
                    _ => return Err(unavailable()),
                };
                inspect_type(*request, ty, item, *from).map(|value| (*value).clone())
            }
        };
        match result {
            Ok(value) => {
                let mut budget = FUEL_LIMIT;
                if let Err(error) = super::charge_value(&mut budget, &value, &site.span) {
                    query_failure = Some(error);
                    return Err(unavailable());
                }
                values.encode(value).ok_or_else(unavailable)
            }
            Err(kind) => {
                query_failure = Some(Error {
                    kind,
                    span: site.span.clone(),
                });
                Err(unavailable())
            }
        }
    };
    let result = nieve_vm::run_compiled(
        &compiled,
        entry.as_str(),
        Vec::new(),
        RunEnvironment {
            host: &mut CompilerHost,
            host_keys: &HashMap::new(),
            sources: &HashMap::new(),
            compiler_query: Some(&mut query),
            services: &ExecutionServices {
                text: text_intrinsics::apply_text_intrinsic,
                debug_value: crate::db::runtime_debug,
                equality_failure: crate::db::runtime_equality_failure,
            },
        },
        RunLimits {
            fuel: FUEL_LIMIT,
            depth: DEPTH_LIMIT,
        },
    );
    if let Some(error) = query_failure {
        return Some(Err(error));
    }
    match result {
        Ok(value) => Some(Ok(values.decode(value)?)),
        Err(error) => Some(Err(Error {
            kind: match error {
                RunError::Limit("fuel") => ErrorKind::FuelLimit,
                RunError::Limit("depth") => ErrorKind::DepthLimit,
                RunError::Limit("value size") => ErrorKind::ValueLimit,
                RunError::Arithmetic("division by zero") => ErrorKind::DivideByZero,
                RunError::Arithmetic("integer overflow") => ErrorKind::Overflow,
                _ => return None,
            },
            span: if matches!(error, RunError::Arithmetic(_)) {
                arithmetic_span.unwrap_or_else(|| expression.span.clone())
            } else {
                expression.span.clone()
            },
        })),
    }
}
pub(crate) fn unavailable_dependency(
    body: &Expression,
    parameters: impl IntoIterator<Item = Name>,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
) -> Option<(Name, Range<usize>)> {
    let mut lower = Lowering::new(program);
    lower.verify_dependencies = true;
    let mut locals = Locals::new();
    for parameter in parameters {
        lower.local(parameter, &mut locals);
    }
    lower.expression(body, &mut locals, 0);
    lower.queries.into_iter().find_map(|site| match site.query {
        Query::UnavailableCall(_, name) => Some((name, site.span)),
        _ => None,
    })
}

struct QuerySite {
    query: Query,
    span: Range<usize>,
}

enum Query {
    Reject(ErrorKind),
    ArithmeticSite,
    UnavailableCall(ErrorKind, Name),
    Intrinsic(Intrinsic),
    Reflect {
        request: Reflection,
        ty: Type,
        from: usize,
    },
}

#[derive(Default)]
struct CompilerValues {
    records: Vec<ItemKey>,
    enums: Vec<ItemKey>,
    opaque: Vec<Value>,
}

fn identity<T: Copy + Eq>(prefix: &str, entries: &mut Vec<T>, entry: T) -> String {
    let index = entries
        .iter()
        .position(|&known| known == entry)
        .unwrap_or_else(|| {
            let index = entries.len();
            entries.push(entry);
            index
        });
    format!("{prefix}{index}")
}

impl CompilerValues {
    fn record(&mut self, owner: ItemKey) -> String {
        identity("comptime_record", &mut self.records, owner)
    }

    fn enum_owner(&mut self, owner: ItemKey) -> Name {
        Name::new(&identity("comptime_enum", &mut self.enums, owner))
    }

    fn opaque_name(&mut self, value: Value) -> Option<String> {
        let index = self.opaque.len();
        if index >= FUEL_LIMIT as usize {
            return None;
        }
        self.opaque.push(value);
        Some(format!("comptime_opaque{index}"))
    }

    fn encode(&mut self, value: Value) -> Option<RunValue> {
        Some(match value {
            Value::Unit => RunValue::Unit,
            Value::Boolean(value) => RunValue::Bool(value),
            Value::String(value) => RunValue::String(value),
            Value::Float(bits) => RunValue::Float(f64::from_bits(bits)),
            Value::Integer {
                negative,
                magnitude,
            } if signed_int64(negative, magnitude).is_some() => {
                RunValue::Int(signed_int64(negative, magnitude)?)
            }
            Value::Integer {
                negative: false,
                magnitude,
            } if u64::try_from(magnitude).is_ok() => {
                ScalarObject::WideUInt(u64::try_from(magnitude).ok()?).compiler_value()
            }
            Value::Char(value) => ScalarObject::Char(value).compiler_value(),
            Value::Bytes(value) => ScalarObject::Bytes(value).compiler_value(),
            Value::List(items) => RunValue::List(
                items
                    .into_iter()
                    .map(|value| self.encode(value))
                    .collect::<Option<_>>()?,
            ),
            Value::Map(items) => RunValue::Map(
                items
                    .into_iter()
                    .map(|(key, value)| Some((self.encode(key)?, self.encode(value)?)))
                    .collect::<Option<_>>()?,
            ),
            Value::Record { owner, fields } => RunValue::Record {
                name: self.record(owner),
                fields: fields
                    .into_iter()
                    .map(|(name, value)| Some((name.to_string(), self.encode(value)?)))
                    .collect::<Option<_>>()?,
            },
            Value::Variant { name, arguments } => self.encode_variant(None, name, arguments)?,
            Value::TypedVariant {
                owner,
                name,
                arguments,
            } => self.encode_variant(Some(owner), name, arguments)?,
            input => RunValue::Record {
                name: self.opaque_name(input)?,
                fields: Vec::new(),
            },
        })
    }

    fn encode_variant(
        &mut self,
        owner: Option<ItemKey>,
        name: Name,
        arguments: Vec<(Option<Name>, Value)>,
    ) -> Option<RunValue> {
        Some(RunValue::Variant {
            name: owner.map_or_else(
                || name.to_string(),
                |owner| {
                    nieve_vm::compiler_variant_name(self.enum_owner(owner).as_str(), name.as_str())
                },
            ),
            arguments: arguments
                .into_iter()
                .map(|(label, value)| {
                    Some((label.map(|label| label.to_string()), self.encode(value)?))
                })
                .collect::<Option<_>>()?,
        })
    }

    fn decode(&self, value: RunValue) -> Option<Value> {
        if let Some(scalar) = ScalarObject::from_compiler_value(&value) {
            return Some(match scalar {
                ScalarObject::WideUInt(value) => Value::Integer {
                    negative: false,
                    magnitude: u128::from(value),
                },
                ScalarObject::Char(value) => Value::Char(value),
                ScalarObject::Bytes(value) => Value::Bytes(value),
            });
        }
        Some(match value {
            RunValue::Unit => Value::Unit,
            RunValue::Bool(value) => Value::Boolean(value),
            RunValue::Int(value) => Value::Integer {
                negative: value < 0,
                magnitude: u128::from(value.unsigned_abs()),
            },
            RunValue::Float(value) => Value::Float(value.to_bits()),
            RunValue::String(value) => Value::String(value),
            RunValue::List(values) => Value::List(
                values
                    .into_iter()
                    .map(|value| self.decode(value))
                    .collect::<Option<_>>()?,
            ),
            RunValue::Record { name, fields } => {
                if let Some(index) = name.strip_prefix("comptime_opaque") {
                    if !fields.is_empty() {
                        return None;
                    }
                    return self.opaque.get(index.parse::<usize>().ok()?).cloned();
                }
                Value::Record {
                    owner: *self.records.get(
                        name.strip_prefix("comptime_record")?
                            .parse::<usize>()
                            .ok()?,
                    )?,
                    fields: fields
                        .into_iter()
                        .map(|(field, value)| Some((Name::new(&field), self.decode(value)?)))
                        .collect::<Option<_>>()?,
                }
            }
            RunValue::Variant { name, arguments } => {
                let (owner, name) = match nieve_vm::compiler_variant_parts(&name) {
                    Some((owner, name)) => {
                        let index = owner.strip_prefix("comptime_enum")?.parse::<usize>().ok()?;
                        (Some(*self.enums.get(index)?), Name::new(name))
                    }
                    None => (None, Name::new(&name)),
                };
                let arguments = arguments
                    .into_iter()
                    .map(|(label, value)| {
                        Some((label.as_deref().map(Name::new), self.decode(value)?))
                    })
                    .collect::<Option<_>>()?;
                match owner {
                    Some(owner) => Value::TypedVariant {
                        owner,
                        name,
                        arguments,
                    },
                    None => Value::Variant { name, arguments },
                }
            }
            RunValue::Map(entries) => Value::Map(
                entries
                    .into_iter()
                    .map(|(key, value)| Some((self.decode(key)?, self.decode(value)?)))
                    .collect::<Option<_>>()?,
            ),
            RunValue::Other(_) => return None,
        })
    }
}

type Locals = HashMap<Name, Name>;
type FunctionInstance = (ProgramKey, Range<usize>, Vec<usize>);

struct Lowering<'a> {
    program: &'a dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    symbols: HashMap<FunctionInstance, Name>,
    verify_dependencies: bool,
    caller_span: Option<Range<usize>>,
    functions: Vec<HirFunction>,
    queries: Vec<QuerySite>,
    values: CompilerValues,
    budget: u32,
    projection_error: Option<Error>,
    next_local: usize,
}

impl<'a> Lowering<'a> {
    fn new(program: &'a dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>) -> Self {
        Self {
            program,
            symbols: HashMap::new(),
            verify_dependencies: false,
            caller_span: None,
            functions: Vec::new(),
            queries: Vec::new(),
            values: CompilerValues::default(),
            budget: FUEL_LIMIT,
            projection_error: None,
            next_local: 0,
        }
    }

    fn fresh_local(&mut self) -> Name {
        let bound = Name::new(&format!("local{}", self.next_local));
        self.next_local += 1;
        bound
    }

    fn local(&mut self, name: Name, locals: &mut Locals) -> Name {
        let bound = self.fresh_local();
        locals.insert(name, bound);
        bound
    }

    fn query(&mut self, query: Query, arguments: Vec<HirExpr>, span: Range<usize>) -> HirExprKind {
        let site = self.queries.len();
        let span = self.caller_span.clone().unwrap_or(span);
        self.queries.push(QuerySite { query, span });
        HirExprKind::Call {
            target: HirCallTarget::CompilerQuery(site),
            arguments,
            effects: Vec::new(),
        }
    }

    fn enter(&mut self, span: &Range<usize>, depth: u16) -> Option<u16> {
        let kind = match self.budget.checked_sub(1) {
            Some(remaining) => {
                self.budget = remaining;
                if depth < DEPTH_LIMIT {
                    return Some(depth + 1);
                }
                ErrorKind::DepthLimit
            }
            None => ErrorKind::FuelLimit,
        };
        self.projection_error = Some(Error {
            kind,
            span: self.caller_span.clone().unwrap_or_else(|| span.clone()),
        });
        None
    }

    fn expression(
        &mut self,
        expression: &Expression,
        locals: &mut Locals,
        depth: u16,
    ) -> Option<HirExpr> {
        let next = self.enter(&expression.span, depth)?;
        let span = expression.span.clone();
        let kind = match &expression.kind {
            Kind::Value(value) => {
                let mut budget = FUEL_LIMIT;
                let source = self.caller_span.as_ref().unwrap_or(&span);
                match super::charge_value(&mut budget, value, source) {
                    Ok(()) => return self.value(value, span, next),
                    Err(error) => self.query(Query::Reject(error.kind), Vec::new(), span.clone()),
                }
            }
            Kind::Literal(key, source) => {
                let source = self.value(source, span.clone(), next)?;
                return self.call(
                    ProgramKey::Literal(*key),
                    vec![Some(source)],
                    Vec::new(),
                    span,
                    next,
                );
            }
            Kind::Local(name, fallback) => {
                if let Some(&local) = locals.get(name) {
                    HirExprKind::Local(local)
                } else if let Some(DefKey::Item(key)) = fallback {
                    return self.call(
                        ProgramKey::Constant(*key),
                        Vec::new(),
                        Vec::new(),
                        span,
                        next,
                    );
                } else {
                    return None;
                }
            }
            Kind::Reflect {
                request,
                ty,
                item,
                from,
            } => {
                let arguments = match item {
                    Some(item) => vec![self.expression(item, locals, next)?],
                    None => Vec::new(),
                };
                self.query(
                    Query::Reflect {
                        request: *request,
                        ty: ty.clone(),
                        from: *from,
                    },
                    arguments,
                    span.clone(),
                )
            }
            Kind::Variant(owner, name, fields) => HirExprKind::Variant {
                name: *name,
                owner: Some(self.values.enum_owner(*owner)),
                fields: fields
                    .iter()
                    .map(|(name, value)| Some((*name, self.expression(value, locals, next)?)))
                    .collect::<Option<_>>()?,
            },
            Kind::Record(owner, fields) => HirExprKind::Record {
                type_name: Some(self.values.record(*owner).into()),
                fields: fields
                    .iter()
                    .map(|(name, value)| Some((*name, self.expression(value, locals, next)?)))
                    .collect::<Option<_>>()?,
            },
            Kind::Field(base, name) => HirExprKind::Field {
                base: Box::new(self.expression(base, locals, next)?),
                name: *name,
            },
            Kind::List(items) => HirExprKind::List {
                items: items
                    .iter()
                    .map(|item| self.expression(item, locals, next))
                    .collect::<Option<_>>()?,
            },
            Kind::Map(entries) => HirExprKind::Map {
                entries: entries
                    .iter()
                    .map(|(key, value)| {
                        Some((
                            self.expression(key, locals, next)?,
                            self.expression(value, locals, next)?,
                        ))
                    })
                    .collect::<Option<_>>()?,
            },
            Kind::Attribute(key, values) => {
                let mut args = Vec::with_capacity(values.len());
                for value in values {
                    args.push(match value {
                        Some(value) => Some(self.value(value, span.clone(), next)?),
                        None => None,
                    });
                }
                return self.call(ProgramKey::Attribute(*key), args, Vec::new(), span, next);
            }
            Kind::Call { .. } => return self.call_expression(expression, &[], locals, next),
            Kind::WriteBack { call, writes } => {
                return self.call_expression(call, writes, locals, next);
            }
            Kind::Block(statements, tail) => {
                let mut locals = locals.clone();
                let statements = statements
                    .iter()
                    .map(|statement| self.statement(statement, &mut locals, next))
                    .collect::<Option<Vec<_>>>()?;
                let tail = match tail {
                    Some(tail) => Some(Box::new(self.expression(tail, &mut locals, next)?)),
                    None => None,
                };
                HirExprKind::Block { statements, tail }
            }
            Kind::If { condition, yes, no } => HirExprKind::If {
                condition: Box::new(self.expression(condition, locals, next)?),
                then_branch: Box::new(self.expression(yes, locals, next)?),
                else_branch: match no {
                    Some(no) => Some(Box::new(self.expression(no, locals, next)?)),
                    None => None,
                },
            },
            Kind::Match(scrutinee, arms) => HirExprKind::Match {
                scrutinee: Box::new(self.expression(scrutinee, locals, next)?),
                arms: arms
                    .iter()
                    .map(|arm| {
                        let mut locals = locals.clone();
                        let pattern = self.pattern(&arm.pattern, &mut locals)?;
                        let guard = match &arm.guard {
                            Some(guard) => Some(self.expression(guard, &mut locals, next)?),
                            None => None,
                        };
                        Some(HirMatchArm {
                            pattern,
                            guard,
                            body: self.expression(&arm.value, &mut locals, next)?,
                        })
                    })
                    .collect::<Option<_>>()?,
            },
            Kind::Invoke(intrinsic, arguments) => {
                let args = arguments
                    .iter()
                    .map(|arg| self.expression(arg, locals, next))
                    .collect::<Option<Vec<_>>>()?;
                if let Some(hook) = hook(*intrinsic) {
                    if trapping_arithmetic(*intrinsic) {
                        self.arithmetic_call(hook, args, span.clone())
                    } else {
                        HirExprKind::Call {
                            target: HirCallTarget::Intrinsic(hook.into()),
                            arguments: args,
                            effects: Vec::new(),
                        }
                    }
                } else if compiler_intrinsic(*intrinsic) {
                    self.query(Query::Intrinsic(*intrinsic), args, span.clone())
                } else {
                    return None;
                }
            }
            Kind::Mutate(_, value)
                if matches!(
                    &value.kind,
                    Kind::Invoke(
                        Intrinsic::BuilderAppend
                            | Intrinsic::BuilderAppendChar
                            | Intrinsic::BuilderClear,
                        _,
                    )
                ) =>
            {
                // Nieve IR writes the returned builder into the receiver's place.
                return self.expression(value, locals, next);
            }
            Kind::Mutate(place, value) => HirExprKind::Block {
                statements: vec![HirStmt::Assign {
                    place: HirPlace {
                        local: *locals.get(&place.name)?,
                        fields: place.fields.clone(),
                    },
                    value: self.expression(value, locals, next)?,
                }],
                tail: None,
            },
        };
        Some(HirExpr { span, kind })
    }

    fn pattern(&mut self, pattern: &Pattern, locals: &mut Locals) -> Option<HirPattern> {
        self.budget = self.budget.checked_sub(1)?;
        Some(match pattern {
            Pattern::Wildcard => HirPattern::Wildcard,
            Pattern::Binding(name) => HirPattern::Bind(self.local(*name, locals)),
            Pattern::Alias(name, target) => {
                let target = self.pattern(target, locals)?;
                HirPattern::Alias(self.local(*name, locals), Box::new(target))
            }
            Pattern::Literal(value) => HirPattern::Literal(literal(value)?),
            Pattern::Variant {
                owner,
                name,
                fields,
                rest,
            } => HirPattern::Variant {
                name: *name,
                owner: Some(self.values.enum_owner(*owner)),
                fields: fields
                    .iter()
                    .map(|(label, pattern)| {
                        Some(HirPatternField {
                            label: *label,
                            pattern: self.pattern(pattern, locals)?,
                        })
                    })
                    .collect::<Option<_>>()?,
                rest: *rest,
            },
        })
    }

    fn arithmetic_call(
        &mut self,
        hook: &str,
        arguments: Vec<HirExpr>,
        span: Range<usize>,
    ) -> HirExprKind {
        let mut statements = Vec::with_capacity(arguments.len() + 1);
        let arguments = arguments
            .into_iter()
            .map(|value| {
                let name = self.fresh_local();
                let span = value.span.clone();
                statements.push(HirStmt::Bind {
                    name,
                    mutable: false,
                    value,
                });
                HirExpr {
                    span,
                    kind: HirExprKind::Local(name),
                }
            })
            .collect();
        statements.push(HirStmt::Evaluate(HirExpr {
            span: span.clone(),
            kind: self.query(Query::ArithmeticSite, Vec::new(), span.clone()),
        }));
        HirExprKind::Block {
            statements,
            tail: Some(Box::new(HirExpr {
                span,
                kind: HirExprKind::Call {
                    target: HirCallTarget::Intrinsic(hook.into()),
                    arguments,
                    effects: Vec::new(),
                },
            })),
        }
    }

    fn call_expression(
        &mut self,
        expression: &Expression,
        write_back: &[(usize, Place)],
        locals: &mut Locals,
        depth: u16,
    ) -> Option<HirExpr> {
        let Kind::Call {
            target,
            parameter_count,
            arguments,
        } = &expression.kind
        else {
            return None;
        };
        let ordered = arguments.windows(2).all(|pair| pair[0].0 < pair[1].0);
        let span = expression.span.clone();
        let mut values = vec![None; *parameter_count];
        let mut statements = Vec::new();
        let mut temporary_writes = Vec::new();
        for (slot, source) in arguments {
            let value = self.expression(source, locals, depth)?;
            let value = if ordered {
                value
            } else {
                let name = self.fresh_local();
                let written = write_back.iter().find(|(position, _)| position == slot);
                statements.push(HirStmt::Bind {
                    name,
                    mutable: written.is_some(),
                    value,
                });
                if let Some((_, place)) = written {
                    temporary_writes.push(HirStmt::Assign {
                        place: HirPlace {
                            local: *locals.get(&place.name)?,
                            fields: place.fields.clone(),
                        },
                        value: HirExpr {
                            span: source.span.clone(),
                            kind: HirExprKind::Local(name),
                        },
                    });
                }
                HirExpr {
                    span: source.span.clone(),
                    kind: HirExprKind::Local(name),
                }
            };
            *values.get_mut(*slot)? = Some(value);
        }
        let call = self.call(
            ProgramKey::Callable(*target),
            values,
            write_back.iter().map(|(slot, _)| *slot).collect(),
            span.clone(),
            depth,
        )?;
        let call = if temporary_writes.is_empty() {
            call
        } else {
            let name = self.fresh_local();
            statements.push(HirStmt::Bind {
                name,
                mutable: false,
                value: call,
            });
            statements.extend(temporary_writes);
            HirExpr {
                span: span.clone(),
                kind: HirExprKind::Local(name),
            }
        };
        Some(if statements.is_empty() {
            call
        } else {
            HirExpr {
                span,
                kind: HirExprKind::Block {
                    statements,
                    tail: Some(Box::new(call)),
                },
            }
        })
    }

    fn statement(
        &mut self,
        statement: &Statement,
        locals: &mut Locals,
        depth: u16,
    ) -> Option<HirStmt> {
        Some(match statement {
            Statement::Bind(name, value) => HirStmt::Bind {
                value: self.expression(value, locals, depth)?,
                name: self.local(*name, locals),
                mutable: true,
            },
            Statement::Assign(name, value) => HirStmt::Assign {
                place: HirPlace {
                    local: *locals.get(name)?,
                    fields: Vec::new(),
                },
                value: self.expression(value, locals, depth)?,
            },
            Statement::Evaluate(value) => HirStmt::Evaluate(self.expression(value, locals, depth)?),
            Statement::For(name, source, body) => {
                let iterable = self.expression(source, locals, depth)?;
                let mut inner = locals.clone();
                let name = self.local(*name, &mut inner);
                HirStmt::For {
                    pattern: HirPattern::Bind(name),
                    iterable,
                    iterator: None,
                    body: self.expression(body, &mut inner, depth)?,
                }
            }
        })
    }

    fn value(&mut self, value: &Value, span: Range<usize>, depth: u16) -> Option<HirExpr> {
        let next = self.enter(&span, depth)?;
        let kind = match value {
            Value::Constant(DefKey::Item(key)) => {
                return self.call(
                    ProgramKey::Constant(*key),
                    Vec::new(),
                    Vec::new(),
                    span,
                    next,
                );
            }
            Value::Record { owner, fields } => HirExprKind::Record {
                type_name: Some(self.values.record(*owner).into()),
                fields: fields
                    .iter()
                    .map(|(name, value)| Some((*name, self.value(value, span.clone(), next)?)))
                    .collect::<Option<_>>()?,
            },
            Value::List(items) => HirExprKind::List {
                items: items
                    .iter()
                    .map(|value| self.value(value, span.clone(), next))
                    .collect::<Option<_>>()?,
            },
            Value::Map(entries) => HirExprKind::Map {
                entries: entries
                    .iter()
                    .map(|(key, value)| {
                        Some((
                            self.value(key, span.clone(), next)?,
                            self.value(value, span.clone(), next)?,
                        ))
                    })
                    .collect::<Option<_>>()?,
            },
            _ => match literal(value) {
                Some(literal) => HirExprKind::Literal(literal),
                None => HirExprKind::Record {
                    type_name: Some(self.values.opaque_name(value.clone())?.into()),
                    fields: Vec::new(),
                },
            },
        };
        Some(HirExpr { span, kind })
    }

    fn call(
        &mut self,
        key: ProgramKey,
        arguments: Vec<Option<HirExpr>>,
        mutable: Vec<usize>,
        span: Range<usize>,
        depth: u16,
    ) -> Option<HirExpr> {
        let failure = (self.program)(key).and_then(|program| {
            if program.parameters.len() == arguments.len() {
                Ok(program)
            } else {
                Err(ErrorKind::Unsupported)
            }
        });
        let program = match failure {
            Ok(program) => program,
            Err(kind) => {
                let rejection =
                    if let ProgramKey::Callable(crate::semantic::BodyKey::Function(function)) = key
                    {
                        Query::UnavailableCall(kind, function.name)
                    } else {
                        Query::Reject(kind)
                    };
                let kind = self.query(
                    rejection,
                    arguments.into_iter().flatten().collect(),
                    span.clone(),
                );
                return Some(HirExpr { span, kind });
            }
        };
        let omitted = if self.verify_dependencies {
            arguments
                .iter()
                .enumerate()
                .filter_map(|(index, argument)| argument.is_none().then_some(index))
                .collect()
        } else {
            Vec::new()
        };
        let parameter_count = arguments.len();
        let arguments = arguments
            .into_iter()
            .map(|value| {
                value.unwrap_or_else(|| HirExpr {
                    span: span.clone(),
                    kind: HirExprKind::Literal(HirLiteral::Omitted),
                })
            })
            .collect();
        let use_span = self.caller_span.clone().unwrap_or_else(|| span.clone());
        let instance = (key, use_span.clone(), omitted.clone());
        let symbol = if let Some(&symbol) = self.symbols.get(&instance) {
            symbol
        } else {
            let symbol = Name::new(&format!("comptime{}", self.symbols.len()));
            self.symbols.insert(instance, symbol);
            let prior_span = self.caller_span.replace(use_span);
            let mut locals = HashMap::new();
            let mut parameters = Vec::new();
            for (index, parameter) in program.parameters.iter().enumerate() {
                let default = match &parameter.default {
                    _ if self.verify_dependencies && !omitted.contains(&index) => None,
                    Some(Ok(value)) => {
                        Some(Box::new(self.expression(value, &mut locals, depth)?))
                    }
                    Some(Err(error)) => Some(Box::new(HirExpr {
                        span: span.clone(),
                        kind: self.query(Query::Reject(error.clone()), Vec::new(), span.clone()),
                    })),
                    None => None,
                };
                parameters.push(HirParam {
                    name: parameter.name.map(|name| self.local(name, &mut locals)),
                    label: None,
                    mutable: parameter.mutable,
                    default,
                });
            }
            let body = self.expression(&program.body, &mut locals, depth)?;
            self.caller_span = prior_span;
            self.functions.push(function(symbol, parameters, body));
            symbol
        };
        Some(HirExpr {
            span,
            kind: HirExprKind::Call {
                target: HirCallTarget::Function {
                    symbol,
                    mutable,
                    parameter_count,
                },
                arguments,
                effects: Vec::new(),
            },
        })
    }
}

fn function(symbol: Name, parameters: Vec<HirParam>, body: HirExpr) -> HirFunction {
    HirFunction {
        name: symbol,
        symbol,
        signature: String::new(),
        parameters,
        body,
    }
}

fn literal(value: &Value) -> Option<HirLiteral> {
    Some(match value {
        Value::Unit => HirLiteral::Unit,
        Value::Boolean(value) => HirLiteral::Bool(*value),
        Value::Integer {
            negative,
            magnitude,
        } => match signed_int64(*negative, *magnitude) {
            Some(value) => HirLiteral::Int(value.to_string().into()),
            None if !negative => HirLiteral::WideUInt(u64::try_from(*magnitude).ok()?),
            None => return None,
        },
        Value::Bytes(value) => HirLiteral::Bytes(value.clone()),
        Value::Float(bits) if f64::from_bits(*bits).is_finite() => {
            HirLiteral::Float(f64::from_bits(*bits).to_string().into())
        }
        Value::String(value) => HirLiteral::String(value.as_str().into()),
        Value::Char(value) => HirLiteral::Char(*value),
        _ => return None,
    })
}

fn compiler_intrinsic(intrinsic: Intrinsic) -> bool {
    matches!(
        intrinsic,
        Intrinsic::FormatPad
            | Intrinsic::FormatRadix
            | Intrinsic::DecodeText
            | Intrinsic::DecodeChar
            | Intrinsic::DecodeBytes
            | Intrinsic::IntegerFits
            | Intrinsic::IntegerValue
            | Intrinsic::Float32Value
            | Intrinsic::Float64Value
            | Intrinsic::FindResource
            | Intrinsic::ReadResource
            | Intrinsic::ModuleCodeObject
            | Intrinsic::ReflectGet
            | Intrinsic::ReflectIsVariant
            | Intrinsic::TypeTest
            | Intrinsic::Throw
    )
}

fn trapping_arithmetic(intrinsic: Intrinsic) -> bool {
    matches!(
        intrinsic,
        Intrinsic::AddInt64
            | Intrinsic::SubtractInt64
            | Intrinsic::MultiplyInt64
            | Intrinsic::DivideInt64
            | Intrinsic::AddUInt64
            | Intrinsic::SubtractUInt64
            | Intrinsic::MultiplyUInt64
            | Intrinsic::DivideUInt64
            | Intrinsic::AddUInt8
            | Intrinsic::SubtractUInt8
            | Intrinsic::MultiplyUInt8
            | Intrinsic::DivideUInt8
    )
}

fn hook(intrinsic: Intrinsic) -> Option<&'static str> {
    let hook = intrinsic.hook();
    ((text_intrinsics::is_text_intrinsic(hook)
        && !matches!(intrinsic, Intrinsic::FormatPad | Intrinsic::FormatRadix))
        || matches!(
            intrinsic,
            Intrinsic::AddInt64
                | Intrinsic::SubtractInt64
                | Intrinsic::MultiplyInt64
                | Intrinsic::DivideInt64
                | Intrinsic::EqualInt64
                | Intrinsic::LessInt64
                | Intrinsic::WrappingAddInt64
                | Intrinsic::WrappingSubtractInt64
                | Intrinsic::WrappingMultiplyInt64
                | Intrinsic::CheckedAddInt64
                | Intrinsic::CheckedSubtractInt64
                | Intrinsic::CheckedMultiplyInt64
                | Intrinsic::AddUInt64
                | Intrinsic::SubtractUInt64
                | Intrinsic::MultiplyUInt64
                | Intrinsic::DivideUInt64
                | Intrinsic::EqualUInt64
                | Intrinsic::LessUInt64
                | Intrinsic::AddUInt8
                | Intrinsic::SubtractUInt8
                | Intrinsic::MultiplyUInt8
                | Intrinsic::DivideUInt8
                | Intrinsic::EqualUInt8
                | Intrinsic::LessUInt8
                | Intrinsic::AddFloat64
                | Intrinsic::SubtractFloat64
                | Intrinsic::MultiplyFloat64
                | Intrinsic::DivideFloat64
                | Intrinsic::EqualFloat64
                | Intrinsic::LessFloat64
                | Intrinsic::Widen
        ))
    .then_some(hook)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(
        expression: &Expression,
        program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    ) -> Option<Value> {
        super::evaluate(expression, program, &|_| None, &|_, _, _, _| {
            Err(ErrorKind::InvalidReflection)
        })
        .and_then(Result::ok)
    }

    fn term(kind: Kind) -> Expression {
        Expression { span: 0..0, kind }
    }

    fn string(value: &str) -> Expression {
        term(Kind::Value(Value::String(value.into())))
    }

    #[test]
    fn vm_preserves_compiler_scalars_across_queries_and_native_operations() {
        let integer = |magnitude| {
            term(Kind::Value(Value::Integer {
                negative: false,
                magnitude,
            }))
        };
        let root = term(Kind::List(vec![
            term(Kind::Invoke(
                Intrinsic::AddUInt64,
                vec![integer(u128::from(u64::MAX) - 1), integer(1)],
            )),
            term(Kind::Invoke(
                Intrinsic::DecodeChar,
                vec![term(Kind::Value(Value::CharLiteral("'λ'".into())))],
            )),
            term(Kind::Value(Value::Bytes(vec![0, 1, 255]))),
        ]));
        assert_eq!(
            evaluate(&root, &|_| Err(ErrorKind::Unsupported)),
            Some(Value::List(vec![
                Value::Integer {
                    negative: false,
                    magnitude: u128::from(u64::MAX)
                },
                Value::Char('λ'),
                Value::Bytes(vec![0, 1, 255]),
            ])),
        );
    }

    #[test]
    fn vm_executes_attribute_with_a_mutating_builder() {
        let builder = Name::new("builder");
        let key = crate::semantic::ItemKey::new(
            0,
            crate::semantic::ItemKind::Attribute,
            Name::new("format"),
            0,
        );
        let body = term(Kind::Block(
            vec![
                Statement::Bind(
                    builder,
                    term(Kind::Invoke(Intrinsic::BuilderNew, Vec::new())),
                ),
                Statement::Evaluate(term(Kind::Mutate(
                    super::super::Place {
                        name: builder,
                        fields: Vec::new(),
                    },
                    Box::new(term(Kind::Invoke(
                        Intrinsic::BuilderAppend,
                        vec![term(Kind::Local(builder, None)), string("compiled")],
                    ))),
                ))),
            ],
            Some(Box::new(term(Kind::Invoke(
                Intrinsic::BuilderBuild,
                vec![term(Kind::Local(builder, None))],
            )))),
        ));
        let compiled_body = Arc::new(Program {
            parameters: Vec::new(),
            body,
        });
        let result = evaluate(&term(Kind::Attribute(key, Vec::new())), &|program| {
            assert!(matches!(program, ProgramKey::Attribute(actual) if actual == key));
            Ok(compiled_body.clone())
        });
        assert_eq!(result, Some(Value::String("compiled".into())));
    }

    #[test]
    fn vm_materializes_nested_constant_values_with_record_identity() {
        let owner = ItemKey::new(2, crate::semantic::ItemKind::Struct, Name::new("Entry"), 1);
        let field = Name::new("items");
        let number = |magnitude| Value::Integer {
            negative: false,
            magnitude,
        };
        let expression = term(Kind::Record(
            owner,
            vec![(
                field,
                term(Kind::Map(vec![(
                    string("first"),
                    term(Kind::List(vec![term(Kind::Invoke(
                        Intrinsic::AddInt64,
                        vec![term(Kind::Value(number(7))), term(Kind::Value(number(2)))],
                    ))])),
                )])),
            )],
        ));
        let expected = Value::Record {
            owner,
            fields: vec![(
                field,
                Value::Map(vec![(
                    Value::String("first".into()),
                    Value::List(vec![number(9)]),
                )]),
            )],
        };
        assert_eq!(
            evaluate(&expression, &|_| Err(ErrorKind::Unsupported)),
            Some(expected)
        );
    }

    #[test]
    fn vm_executes_omitted_defaults_writeback_and_typed_patterns() {
        let number = |magnitude| {
            term(Kind::Value(Value::Integer {
                negative: false,
                magnitude,
            }))
        };
        let local = |name| term(Kind::Local(name, None));
        let value = Name::new("value");
        let step = Name::new("step");
        let matched = Name::new("matched");
        let key = crate::semantic::BodyKey::Item(ItemKey::new(
            0,
            crate::semantic::ItemKind::Struct,
            Name::new("bump"),
            0,
        ));
        let owner = ItemKey::new(0, crate::semantic::ItemKind::Enum, Name::new("Result"), 0);
        let ok = Name::new("Ok");
        let helper = Arc::new(Program {
            parameters: vec![
                super::super::Parameter {
                    name: Some(value),
                    mutable: true,
                    default: None,
                },
                super::super::Parameter {
                    name: Some(step),
                    mutable: false,
                    default: Some(Ok(number(3))),
                },
            ],
            body: term(Kind::Block(
                vec![Statement::Assign(
                    value,
                    term(Kind::Invoke(
                        Intrinsic::AddInt64,
                        vec![local(value), local(step)],
                    )),
                )],
                None,
            )),
        });
        let root = term(Kind::Block(
            vec![
                Statement::Bind(value, number(7)),
                Statement::Evaluate(term(Kind::WriteBack {
                    call: Box::new(term(Kind::Call {
                        target: key,
                        parameter_count: 2,
                        arguments: vec![(0, local(value))],
                    })),
                    writes: vec![(
                        0,
                        super::super::Place {
                            name: value,
                            fields: Vec::new(),
                        },
                    )],
                })),
            ],
            Some(Box::new(term(Kind::Match(
                Box::new(term(Kind::Variant(owner, ok, vec![(None, local(value))]))),
                vec![super::super::Arm {
                    pattern: Pattern::Variant {
                        owner,
                        name: ok,
                        fields: vec![(None, Pattern::Binding(matched))],
                        rest: false,
                    },
                    guard: None,
                    value: local(matched),
                }],
            )))),
        ));
        assert_eq!(
            evaluate(&root, &|program| {
                assert!(matches!(program, ProgramKey::Callable(actual) if actual == key));
                Ok(helper.clone())
            }),
            Some(Value::Integer {
                negative: false,
                magnitude: 10
            }),
        );
    }

    #[test]
    fn vm_matches_a_character_by_value() {
        let root = term(Kind::Match(
            Box::new(term(Kind::Value(Value::Char('λ')))),
            vec![super::super::Arm {
                pattern: Pattern::Literal(Value::Char('λ')),
                guard: None,
                value: term(Kind::Value(Value::Boolean(true))),
            }],
        ));
        assert_eq!(
            evaluate(&root, &|_| Err(ErrorKind::Unsupported)),
            Some(Value::Boolean(true)),
        );
    }

    #[test]
    fn vm_matches_a_native_checked_result_as_an_option() {
        let option = ItemKey::new(0, crate::semantic::ItemKind::Enum, Name::new("Option"), 0);
        let value = Name::new("value");
        let integer = |magnitude| {
            term(Kind::Value(Value::Integer {
                negative: false,
                magnitude,
            }))
        };
        let root = term(Kind::Match(
            Box::new(term(Kind::Invoke(
                Intrinsic::CheckedAddInt64,
                vec![integer(40), integer(2)],
            ))),
            vec![super::super::Arm {
                pattern: Pattern::Variant {
                    owner: option,
                    name: Name::new("Some"),
                    fields: vec![(None, Pattern::Binding(value))],
                    rest: false,
                },
                guard: None,
                value: term(Kind::Local(value, None)),
            }],
        ));
        assert_eq!(
            evaluate(&root, &|_| Err(ErrorKind::Unsupported)),
            Some(Value::Integer {
                negative: false,
                magnitude: 42
            }),
        );
    }

    #[test]
    fn vm_reports_the_native_arithmetic_operation_span() {
        let integer = |magnitude| {
            term(Kind::Value(Value::Integer {
                negative: false,
                magnitude,
            }))
        };
        let span = 12..24;
        let root = term(Kind::List(vec![Expression {
            span: span.clone(),
            kind: Kind::Invoke(Intrinsic::DivideInt64, vec![integer(1), integer(0)]),
        }]));
        assert_eq!(
            super::evaluate(
                &root,
                &|_| Err(ErrorKind::Unsupported),
                &|_| None,
                &|_, _, _, _| Err(ErrorKind::InvalidReflection),
            ),
            Some(Err(Error {
                kind: ErrorKind::DivideByZero,
                span
            })),
        );
    }

    #[test]
    fn vm_reports_a_typed_throw_at_the_guest_source_span() {
        let owner = ItemKey::new(0, crate::semantic::ItemKind::Enum, Name::new("Failure"), 0);
        let span = 12..24;
        let root = term(Kind::Block(
            vec![],
            Some(Box::new(Expression {
                span: span.clone(),
                kind: Kind::Invoke(
                    Intrinsic::Throw,
                    vec![term(Kind::Variant(
                        owner,
                        Name::new("Broken"),
                        vec![(None, string("bad input"))],
                    ))],
                ),
            })),
        ));
        let kind = ErrorKind::Thrown {
            message: Some("Broken: bad input".into()),
        };
        let run =
            |root: &Expression, lookup: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>| {
                super::evaluate(root, lookup, &|_| None, &|_, _, _, _| {
                    Err(ErrorKind::InvalidReflection)
                })
            };
        assert_eq!(
            run(&root, &|_| Err(ErrorKind::Unsupported)),
            Some(Err(Error {
                kind: kind.clone(),
                span
            })),
        );

        let call = Expression {
            span: 35..43,
            kind: Kind::Attribute(ItemKey::attribute(0, Name::new("validate"), 0), Vec::new()),
        };
        let helper = Arc::new(Program {
            parameters: Vec::new(),
            body: root,
        });
        assert_eq!(
            run(&call, &|_| Ok(helper.clone())),
            Some(Err(Error { kind, span: 35..43 })),
        );
    }

    #[test]
    fn vm_exhausts_the_compiler_fuel_budget_in_nested_loops() {
        let sequence = || term(Kind::Value(Value::List(vec![Value::Unit; 105])));
        let body = term(Kind::Block(
            vec![Statement::For(
                Name::new("inner"),
                sequence(),
                term(Kind::Value(Value::Unit)),
            )],
            None,
        ));
        let root = term(Kind::Block(
            vec![Statement::For(Name::new("outer"), sequence(), body)],
            None,
        ));
        assert_eq!(
            super::evaluate(
                &root,
                &|_| Err(ErrorKind::Unsupported),
                &|_| None,
                &|_, _, _, _| Err(ErrorKind::InvalidReflection)
            ),
            Some(Err(Error {
                kind: ErrorKind::FuelLimit,
                span: 0..0
            })),
        );
    }
}
