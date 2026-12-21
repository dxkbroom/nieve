//! Link compiler-owned HIR operands and queries for shared VM execution.

use std::{collections::HashMap, ops::Range, sync::Arc};

use nieve_base::Name;
use nieve_ir::execution::{RunError, RunLimits, RunValue};
use nieve_ir::hir::{
    HirCallTarget, HirExpr, HirExprKind, HirFunction, HirLiteral, HirMatchArm, HirParam,
    HirPattern, HirPatternField, HirPlace, HirStmt,
};
use nieve_vm::RunEnvironment;

use super::compiler_services::signed_int64;
use super::{
    CompilerIntrinsic, CompilerKind, CompilerPattern, DEPTH_LIMIT, Error, ErrorKind, Expression,
    FUEL_LIMIT, Intrinsic, Kind, Program, ProgramKey,
};
use super::{InspectType, Pattern, Place, ReadResource, Reflection, Statement, Value};
use crate::semantic::{DefKey, ItemKey, Type};

pub(crate) fn evaluate(
    expression: &Expression,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    resource: &ReadResource<'_>,
    inspect_type: &InspectType<'_>,
) -> Option<Result<Value, Error>> {
    // A literal whose decoder did not pass checking has no guest program to run.
    let literal_program = match &expression.kind {
        Kind::Extension(CompilerKind::Literal(key, _)) => {
            match program(ProgramKey::Literal(*key)) {
                Ok(body) => Some((ProgramKey::Literal(*key), body)),
                Err(kind) => {
                    return Some(Err(Error {
                        kind,
                        span: expression.span.clone(),
                    }));
                }
            }
        }
        _ => None,
    };
    let program = |key| match &literal_program {
        Some((literal, body)) if *literal == key => Ok(Arc::clone(body)),
        _ => program(key),
    };
    let mut lower = Linker::new(&program);
    let entry = Name::new("comptime");
    let Some(body) = lower.expression(expression, &mut HashMap::new(), 0) else {
        return lower.projection_error.map(Err);
    };
    lower.functions.insert(0, function(entry, Vec::new(), body));
    let compiled = nieve_vm::compile_functions(&lower.functions).ok()?;
    let mut values = lower.values;
    let mut query_failure = None;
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
        RunEnvironment::Compiler { query: &mut query },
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
        Err(failure) => Some(Err(Error {
            kind: match failure.error {
                RunError::Limit("fuel") => ErrorKind::FuelLimit,
                RunError::Limit("depth") => ErrorKind::DepthLimit,
                RunError::Limit("value size") => ErrorKind::ValueLimit,
                RunError::Arithmetic("division by zero") => ErrorKind::DivideByZero,
                RunError::Arithmetic("integer overflow") => ErrorKind::Overflow,
                RunError::Thrown(message) => ErrorKind::Thrown { message },
                RunError::ThrownRange {
                    message,
                    start,
                    length,
                } => ErrorKind::ThrownRange(message, start, length),
                _ => return None,
            },
            span: failure
                .location
                .map_or_else(|| expression.span.clone(), |location| location.span),
        })),
    }
}
pub(crate) fn unavailable_dependency(
    body: &Expression,
    parameters: impl IntoIterator<Item = Name>,
    program: &dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
) -> Option<(Name, Range<usize>)> {
    let mut lower = Linker::new(program);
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

    fn opaque_handle(&mut self, value: Value) -> Option<u32> {
        let index = self.opaque.len();
        if index >= FUEL_LIMIT as usize {
            return None;
        }
        self.opaque.push(value);
        u32::try_from(index).ok()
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
            } if u64::try_from(magnitude).is_ok() => RunValue::UInt(u64::try_from(magnitude).ok()?),
            Value::Integer {
                negative,
                magnitude,
            } => RunValue::WideInteger {
                negative,
                magnitude,
            },
            Value::Char(value) => RunValue::Char(value),
            Value::Bytes(value) => RunValue::Bytes(value),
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
            input => RunValue::CompilerHandle(self.opaque_handle(input)?),
        })
    }

    fn encode_variant(
        &mut self,
        owner: Option<ItemKey>,
        name: Name,
        arguments: Vec<(Option<Name>, Value)>,
    ) -> Option<RunValue> {
        Some(RunValue::Variant {
            owner: owner.map(|owner| self.enum_owner(owner).to_string()),
            name: name.to_string(),
            arguments: arguments
                .into_iter()
                .map(|(label, value)| {
                    Some((label.map(|label| label.to_string()), self.encode(value)?))
                })
                .collect::<Option<_>>()?,
        })
    }

    fn decode(&self, value: RunValue) -> Option<Value> {
        Some(match value {
            RunValue::Unit => Value::Unit,
            RunValue::Bool(value) => Value::Boolean(value),
            RunValue::Int(value) => Value::Integer {
                negative: value < 0,
                magnitude: u128::from(value.unsigned_abs()),
            },
            RunValue::UInt(value) => Value::Integer {
                negative: false,
                magnitude: u128::from(value),
            },
            RunValue::WideInteger {
                negative,
                magnitude,
            } => Value::Integer {
                negative,
                magnitude,
            },
            RunValue::Char(value) => Value::Char(value),
            RunValue::Bytes(value) => Value::Bytes(value),
            RunValue::Float(value) => Value::Float(value.to_bits()),
            RunValue::String(value) => Value::String(value),
            RunValue::List(values) => Value::List(
                values
                    .into_iter()
                    .map(|value| self.decode(value))
                    .collect::<Option<_>>()?,
            ),
            RunValue::Record { name, fields } => Value::Record {
                owner: *self.records.get(
                    name.strip_prefix("comptime_record")?
                        .parse::<usize>()
                        .ok()?,
                )?,
                fields: fields
                    .into_iter()
                    .map(|(field, value)| Some((Name::new(&field), self.decode(value)?)))
                    .collect::<Option<_>>()?,
            },
            RunValue::Variant {
                owner,
                name,
                arguments,
            } => {
                let owner = match owner {
                    Some(owner) => {
                        let index = owner.strip_prefix("comptime_enum")?.parse::<usize>().ok()?;
                        Some(*self.enums.get(index)?)
                    }
                    None => None,
                };
                let name = Name::new(&name);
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
            RunValue::CompilerHandle(handle) => self.opaque.get(handle as usize)?.clone(),
            RunValue::Other(_) => return None,
        })
    }
}

type Locals = HashMap<Name, Name>;
type FunctionInstance = (ProgramKey, Range<usize>, Vec<usize>);

struct Linker<'a> {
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

impl<'a> Linker<'a> {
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
        let span = self
            .caller_span
            .clone()
            .unwrap_or_else(|| expression.span.clone());
        let kind = match &expression.kind {
            Kind::Extension(CompilerKind::Reject(error)) => {
                self.query(Query::Reject(error.clone()), Vec::new(), span.clone())
            }
            Kind::Extension(CompilerKind::Value(value)) => {
                let mut budget = FUEL_LIMIT;
                let source = self.caller_span.as_ref().unwrap_or(&span);
                match super::charge_value(&mut budget, value, source) {
                    Ok(()) => return self.value(value, span, next),
                    Err(error) => self.query(Query::Reject(error.kind), Vec::new(), span.clone()),
                }
            }
            Kind::Extension(CompilerKind::Literal(key, source)) => {
                let source = self.value(source, span.clone(), next)?;
                return self.call(
                    ProgramKey::Literal(*key),
                    vec![Some(source)],
                    Vec::new(),
                    span,
                    next,
                );
            }
            Kind::Extension(CompilerKind::Local(name, fallback)) => {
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
            Kind::Extension(CompilerKind::Function(target, count)) => {
                let call = self.call(
                    ProgramKey::Callable(*target),
                    vec![None; *count],
                    Vec::new(),
                    span.clone(),
                    next,
                )?;
                match call.kind {
                    HirExprKind::Call {
                        target: HirCallTarget::Function { symbol, .. },
                        ..
                    } => HirExprKind::Literal(HirLiteral::Function(symbol)),
                    _ => return Some(call),
                }
            }
            Kind::Lambda {
                parameters,
                body,
                captures,
            } => {
                let captures = captures
                    .iter()
                    .map(|name| locals.get(name).copied())
                    .collect::<Option<Vec<_>>>()?;
                let mut inner = locals.clone();
                let parameters = parameters
                    .iter()
                    .map(|name| self.local(*name, &mut inner))
                    .collect();
                HirExprKind::Lambda {
                    parameters,
                    captures,
                    body: Box::new(self.expression(body, &mut inner, next)?),
                }
            }
            Kind::Call {
                target: HirCallTarget::Dynamic(name),
                arguments,
                effects,
            } => HirExprKind::Call {
                target: HirCallTarget::Dynamic(*locals.get(name)?),
                arguments: arguments
                    .iter()
                    .map(|arg| self.expression(arg, locals, next))
                    .collect::<Option<_>>()?,
                effects: effects.clone(),
            },
            Kind::Extension(CompilerKind::Reflect {
                request,
                ty,
                item,
                from,
            }) => {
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
            Kind::Extension(CompilerKind::Variant(owner, name, fields)) => HirExprKind::Variant {
                name: *name,
                owner: Some(self.values.enum_owner(*owner)),
                fields: fields
                    .iter()
                    .map(|(name, value)| Some((*name, self.expression(value, locals, next)?)))
                    .collect::<Option<_>>()?,
            },
            Kind::Extension(CompilerKind::Record(owner, fields)) => HirExprKind::Record {
                type_name: Some(self.values.record(*owner).into()),
                fields: fields
                    .iter()
                    .map(|(name, value)| Some((*name, self.expression(value, locals, next)?)))
                    .collect::<Option<_>>()?,
            },
            Kind::Field { base, name } => HirExprKind::Field {
                base: Box::new(self.expression(base, locals, next)?),
                name: *name,
            },
            Kind::List { items } => HirExprKind::List {
                items: items
                    .iter()
                    .map(|item| self.expression(item, locals, next))
                    .collect::<Option<_>>()?,
            },
            Kind::Map { entries } => HirExprKind::Map {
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
            Kind::Extension(CompilerKind::Attribute(key, values)) => {
                let mut args = Vec::with_capacity(values.len());
                for value in values {
                    args.push(match value {
                        Some(value) => Some(self.value(value, span.clone(), next)?),
                        None => None,
                    });
                }
                return self.call(ProgramKey::Attribute(*key), args, Vec::new(), span, next);
            }
            Kind::Extension(CompilerKind::Call { .. }) => {
                return self.call_expression(expression, &[], locals, next);
            }
            Kind::Extension(CompilerKind::WriteBack { call, writes }) => {
                return self.call_expression(call, writes, locals, next);
            }
            Kind::Block { statements, tail } => {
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
            Kind::If {
                condition,
                then_branch: yes,
                else_branch: no,
            } => HirExprKind::If {
                condition: Box::new(self.expression(condition, locals, next)?),
                then_branch: Box::new(self.expression(yes, locals, next)?),
                else_branch: match no {
                    Some(no) => Some(Box::new(self.expression(no, locals, next)?)),
                    None => None,
                },
            },
            Kind::Match { scrutinee, arms } => HirExprKind::Match {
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
                            body: self.expression(&arm.body, &mut locals, next)?,
                        })
                    })
                    .collect::<Option<_>>()?,
            },
            Kind::Call {
                target: HirCallTarget::Intrinsic(hook),
                arguments,
                effects,
            } => HirExprKind::Call {
                target: HirCallTarget::Intrinsic(hook.clone()),
                arguments: arguments
                    .iter()
                    .map(|arg| self.expression(arg, locals, next))
                    .collect::<Option<_>>()?,
                effects: effects.clone(),
            },
            Kind::Extension(CompilerKind::Invoke(intrinsic, arguments)) => {
                let arguments = arguments
                    .iter()
                    .map(|arg| self.expression(arg, locals, next))
                    .collect::<Option<_>>()?;
                if intrinsic.implementation()
                    == nieve_ir::intrinsic::IntrinsicImplementation::Compiler
                {
                    self.query(Query::Intrinsic(*intrinsic), arguments, span.clone())
                } else {
                    return None;
                }
            }
            Kind::Literal(value) => HirExprKind::Literal(value.clone()),
            Kind::Local(name) => HirExprKind::Local(*locals.get(name)?),
            Kind::Give { value } => HirExprKind::Give {
                value: match value {
                    Some(value) => Some(Box::new(self.expression(value, locals, next)?)),
                    None => None,
                },
            },
            Kind::Return { value } => HirExprKind::Return {
                value: match value {
                    Some(value) => Some(Box::new(self.expression(value, locals, next)?)),
                    None => None,
                },
            },
            _ => return None,
        };
        Some(HirExpr { span, kind })
    }

    fn pattern(&mut self, pattern: &Pattern, locals: &mut Locals) -> Option<HirPattern> {
        self.budget = self.budget.checked_sub(1)?;
        Some(match pattern {
            Pattern::Wildcard => HirPattern::Wildcard,
            Pattern::Bind(name) => HirPattern::Bind(self.local(*name, locals)),
            Pattern::Alias(name, target) => {
                let target = self.pattern(target, locals)?;
                HirPattern::Alias(self.local(*name, locals), Box::new(target))
            }
            Pattern::Extension(CompilerPattern::Literal(value)) => {
                HirPattern::Literal(literal(value)?)
            }
            Pattern::Extension(CompilerPattern::Variant {
                owner,
                name,
                fields,
                rest,
            }) => HirPattern::Variant {
                name: if owner.kind == crate::semantic::ItemKind::Struct {
                    Name::new(&self.values.record(*owner))
                } else {
                    *name
                },
                owner: if owner.kind == crate::semantic::ItemKind::Struct {
                    None
                } else {
                    Some(self.values.enum_owner(*owner))
                },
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
            Pattern::Literal(value) => HirPattern::Literal(value.clone()),
            _ => return None,
        })
    }

    fn call_expression(
        &mut self,
        expression: &Expression,
        write_back: &[(usize, Place)],
        locals: &mut Locals,
        depth: u16,
    ) -> Option<HirExpr> {
        let Kind::Extension(CompilerKind::Call {
            target,
            parameter_count,
            arguments,
        }) = &expression.kind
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
                            local: *locals.get(&place.local)?,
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
            Statement::Bind { name, value, .. } => HirStmt::Bind {
                value: self.expression(value, locals, depth)?,
                name: self.local(*name, locals),
                mutable: true,
            },
            Statement::Assign { place, value } => HirStmt::Assign {
                place: HirPlace {
                    local: *locals.get(&place.local)?,
                    fields: place.fields.clone(),
                },
                value: self.expression(value, locals, depth)?,
            },
            Statement::Evaluate(value) => HirStmt::Evaluate(self.expression(value, locals, depth)?),
            Statement::For {
                pattern,
                iterable: source,
                body,
                ..
            } => {
                let iterable = self.expression(source, locals, depth)?;
                let mut inner = locals.clone();
                let pattern = self.pattern(pattern, &mut inner)?;
                HirStmt::For {
                    pattern,
                    iterable,
                    iterator: None,
                    body: self.expression(body, &mut inner, depth)?,
                }
            }
            _ => return None,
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
            Value::Variant { name, arguments } => HirExprKind::Variant {
                name: *name,
                owner: None,
                fields: arguments
                    .iter()
                    .map(|(label, value)| Some((*label, self.value(value, span.clone(), next)?)))
                    .collect::<Option<_>>()?,
            },
            Value::TypedVariant {
                owner,
                name,
                arguments,
            } => HirExprKind::Variant {
                name: *name,
                owner: Some(self.values.enum_owner(*owner)),
                fields: arguments
                    .iter()
                    .map(|(label, value)| Some((*label, self.value(value, span.clone(), next)?)))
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
                None => HirExprKind::Literal(HirLiteral::CompilerHandle(
                    self.values.opaque_handle(value.clone())?,
                )),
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
                    Some(value) => Some(Box::new(self.expression(value, &mut locals, depth)?)),
                    None => None,
                };
                parameters.push(HirParam {
                    name: parameter.name.map(|name| self.local(name, &mut locals)),
                    label: parameter.label,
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
            None if !negative && u64::try_from(*magnitude).is_ok() => {
                HirLiteral::WideUInt(u64::try_from(*magnitude).ok()?)
            }
            None => HirLiteral::WideInteger {
                negative: *negative,
                magnitude: *magnitude,
            },
        },
        Value::Bytes(value) => HirLiteral::Bytes(value.clone()),
        Value::Float(bits) => HirLiteral::Float(f64::from_bits(*bits).to_string().into()),
        Value::String(value) => HirLiteral::String(value.as_str().into()),
        Value::Char(value) => HirLiteral::Char(*value),
        _ => return None,
    })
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
        term(Kind::Extension(CompilerKind::Value(Value::String(
            value.into(),
        ))))
    }

    #[test]
    fn vm_formats_a_wide_integer_without_a_compiler_value_callback() {
        let root = term(super::super::invoke(
            Intrinsic::FormatRadix,
            vec![
                term(Kind::Extension(CompilerKind::Value(Value::Integer {
                    negative: false,
                    magnitude: u128::MAX,
                }))),
                term(Kind::Extension(CompilerKind::Value(Value::Variant {
                    name: Name::new("Hex"),
                    arguments: Vec::new(),
                }))),
                term(Kind::Literal(HirLiteral::Bool(true))),
                term(Kind::Literal(HirLiteral::Bool(false))),
            ],
        ));
        assert_eq!(
            evaluate(&root, &|_| Err(ErrorKind::Unsupported)),
            Some(Value::String("0xffffffffffffffffffffffffffffffff".into()))
        );
    }

    #[test]
    fn vm_preserves_compiler_scalars_across_queries_and_native_operations() {
        let integer = |magnitude| {
            term(Kind::Extension(CompilerKind::Value(Value::Integer {
                negative: false,
                magnitude,
            })))
        };
        let root = term(Kind::List {
            items: vec![
                term(super::super::invoke(
                    Intrinsic::AddUInt64,
                    vec![integer(u128::from(u64::MAX) - 1), integer(1)],
                )),
                term(super::super::invoke(
                    Intrinsic::DecodeChar,
                    vec![term(Kind::Extension(CompilerKind::Value(
                        Value::CharLiteral("'λ'".into()),
                    )))],
                )),
                term(Kind::Extension(CompilerKind::Value(Value::Bytes(vec![
                    0, 1, 255,
                ])))),
            ],
        });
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
        let body = term(Kind::Block {
            statements: vec![
                Statement::Bind {
                    name: builder,
                    mutable: true,
                    value: term(super::super::invoke(Intrinsic::BuilderNew, Vec::new())),
                },
                Statement::Evaluate(term(super::super::invoke(
                    Intrinsic::BuilderAppend,
                    vec![
                        term(Kind::Extension(CompilerKind::Local(builder, None))),
                        string("compiled"),
                    ],
                ))),
            ],
            tail: Some(Box::new(term(super::super::invoke(
                Intrinsic::BuilderBuild,
                vec![term(Kind::Extension(CompilerKind::Local(builder, None)))],
            )))),
        });
        let compiled_body = Arc::new(super::super::program(Vec::new(), body));
        let result = evaluate(
            &term(Kind::Extension(CompilerKind::Attribute(key, Vec::new()))),
            &|program| {
                assert!(matches!(program, ProgramKey::Attribute(actual) if actual == key));
                Ok(compiled_body.clone())
            },
        );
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
        let expression = term(Kind::Extension(CompilerKind::Record(
            owner,
            vec![(
                field,
                term(Kind::Map {
                    entries: vec![(
                        string("first"),
                        term(Kind::List {
                            items: vec![term(super::super::invoke(
                                Intrinsic::AddInt64,
                                vec![
                                    term(Kind::Extension(CompilerKind::Value(number(7)))),
                                    term(Kind::Extension(CompilerKind::Value(number(2)))),
                                ],
                            ))],
                        }),
                    )],
                }),
            )],
        )));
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
            term(Kind::Extension(CompilerKind::Value(Value::Integer {
                negative: false,
                magnitude,
            })))
        };
        let local = |name| term(Kind::Extension(CompilerKind::Local(name, None)));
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
        let helper = Arc::new(super::super::program(
            vec![
                super::super::Parameter {
                    label: None,
                    name: Some(value),
                    mutable: true,
                    default: None,
                },
                super::super::Parameter {
                    label: None,
                    name: Some(step),
                    mutable: false,
                    default: Some(Box::new(number(3))),
                },
            ],
            term(Kind::Block {
                statements: vec![Statement::Assign {
                    place: Place {
                        local: value,
                        fields: Vec::new(),
                    },
                    value: term(super::super::invoke(
                        Intrinsic::AddInt64,
                        vec![local(value), local(step)],
                    )),
                }],
                tail: None,
            }),
        ));
        let root = term(Kind::Block {
            statements: vec![
                Statement::Bind {
                    name: value,
                    mutable: true,
                    value: number(7),
                },
                Statement::Evaluate(term(Kind::Extension(CompilerKind::WriteBack {
                    call: Box::new(term(Kind::Extension(CompilerKind::Call {
                        target: key,
                        parameter_count: 2,
                        arguments: vec![(0, local(value))],
                    }))),
                    writes: vec![(
                        0,
                        super::super::Place {
                            local: value,
                            fields: Vec::new(),
                        },
                    )],
                }))),
            ],
            tail: Some(Box::new(term(Kind::Match {
                scrutinee: Box::new(term(Kind::Extension(CompilerKind::Variant(
                    owner,
                    ok,
                    vec![(None, local(value))],
                )))),
                arms: vec![super::super::Arm {
                    pattern: Pattern::Extension(CompilerPattern::Variant {
                        owner,
                        name: ok,
                        fields: vec![(None, Pattern::Bind(matched))],
                        rest: false,
                    }),
                    guard: None,
                    body: local(matched),
                }],
            }))),
        });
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
        let root = term(Kind::Match {
            scrutinee: Box::new(term(Kind::Extension(CompilerKind::Value(Value::Char('λ'))))),
            arms: vec![super::super::Arm {
                pattern: Pattern::Extension(CompilerPattern::Literal(Value::Char('λ'))),
                guard: None,
                body: term(Kind::Extension(CompilerKind::Value(Value::Boolean(true)))),
            }],
        });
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
            term(Kind::Extension(CompilerKind::Value(Value::Integer {
                negative: false,
                magnitude,
            })))
        };
        let root = term(Kind::Match {
            scrutinee: Box::new(term(super::super::invoke(
                Intrinsic::CheckedAddInt64,
                vec![integer(40), integer(2)],
            ))),
            arms: vec![super::super::Arm {
                pattern: Pattern::Extension(CompilerPattern::Variant {
                    owner: option,
                    name: Name::new("Some"),
                    fields: vec![(None, Pattern::Bind(value))],
                    rest: false,
                }),
                guard: None,
                body: term(Kind::Extension(CompilerKind::Local(value, None))),
            }],
        });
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
            term(Kind::Extension(CompilerKind::Value(Value::Integer {
                negative: false,
                magnitude,
            })))
        };
        let span = 12..24;
        let root = term(Kind::List {
            items: vec![Expression {
                span: span.clone(),
                kind: super::super::invoke(Intrinsic::DivideInt64, vec![integer(1), integer(0)]),
            }],
        });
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
        let root = term(Kind::Block {
            statements: vec![],
            tail: Some(Box::new(Expression {
                span: span.clone(),
                kind: super::super::invoke(
                    Intrinsic::Throw,
                    vec![term(Kind::Extension(CompilerKind::Variant(
                        owner,
                        Name::new("Broken"),
                        vec![(None, string("bad input"))],
                    )))],
                ),
            })),
        });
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
            kind: Kind::Extension(CompilerKind::Attribute(
                ItemKey::attribute(0, Name::new("validate"), 0),
                Vec::new(),
            )),
        };
        let helper = Arc::new(super::super::program(Vec::new(), root));
        assert_eq!(
            run(&call, &|_| Ok(helper.clone())),
            Some(Err(Error { kind, span: 35..43 })),
        );
    }

    #[test]
    fn vm_exhausts_the_compiler_fuel_budget_in_nested_loops() {
        let sequence = || {
            term(Kind::Extension(CompilerKind::Value(Value::List(
                vec![Value::Unit; 105],
            ))))
        };
        let body = term(Kind::Block {
            statements: vec![Statement::For {
                pattern: Pattern::Bind(Name::new("inner")),
                iterable: sequence(),
                iterator: None,
                body: term(Kind::Extension(CompilerKind::Value(Value::Unit))),
            }],
            tail: None,
        });
        let root = term(Kind::Block {
            statements: vec![Statement::For {
                pattern: Pattern::Bind(Name::new("outer")),
                iterable: sequence(),
                iterator: None,
                body,
            }],
            tail: None,
        });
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
