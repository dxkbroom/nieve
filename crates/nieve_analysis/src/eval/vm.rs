//! Project verified compile-time programs onto the same HIR and VM used by runtime callers.

use std::{collections::HashMap, ops::Range, sync::Arc};

use nieve_base::Name;
use nieve_ir::execution::{CallableKey, Host, RunLimits, RunValue};
use nieve_ir::hir::{
    HirCallTarget, HirExpr, HirExprKind, HirFunction, HirLiteral, HirParam, HirPlace, HirStmt,
};
use nieve_vm::{ExecutionServices, RunEnvironment};

use super::{DEPTH_LIMIT, ErrorKind, Expression, FUEL_LIMIT, Intrinsic, Kind, Program, ProgramKey};
use super::{Statement, Value, text_intrinsics};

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
) -> Option<Value> {
    let mut lower = Lowering {
        program,
        symbols: HashMap::new(),
        functions: Vec::new(),
        budget: FUEL_LIMIT,
        next_local: 0,
    };
    let entry = Name::new("comptime");
    let body = lower.expression(expression, &mut HashMap::new(), 0)?;
    lower.functions.insert(0, function(entry, Vec::new(), body));
    let compiled =
        nieve_vm::compile_functions(&lower.functions, text_intrinsics::is_text_intrinsic).ok()?;
    match nieve_vm::run_compiled(
        &compiled,
        entry.as_str(),
        Vec::new(),
        RunEnvironment {
            host: &mut CompilerHost,
            host_keys: &HashMap::new(),
            sources: &HashMap::new(),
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
    )
    .ok()?
    {
        RunValue::Unit => Some(Value::Unit),
        RunValue::Bool(value) => Some(Value::Boolean(value)),
        RunValue::Int(value) => Some(Value::Integer {
            negative: value < 0,
            magnitude: u128::from(value.unsigned_abs()),
        }),
        RunValue::String(value) => Some(Value::String(value)),
        _ => None,
    }
}

type Locals = HashMap<Name, Name>;

struct Lowering<'a> {
    program: &'a dyn Fn(ProgramKey) -> Result<Arc<Program>, ErrorKind>,
    symbols: HashMap<ProgramKey, Name>,
    functions: Vec<HirFunction>,
    budget: u32,
    next_local: usize,
}

impl Lowering<'_> {
    fn local(&mut self, name: Name, locals: &mut Locals) -> Name {
        let bound = Name::new(&format!("local{}", self.next_local));
        self.next_local += 1;
        locals.insert(name, bound);
        bound
    }

    fn expression(
        &mut self,
        expression: &Expression,
        locals: &mut Locals,
        depth: u16,
    ) -> Option<HirExpr> {
        self.budget = self.budget.checked_sub(1)?;
        if depth >= DEPTH_LIMIT {
            return None;
        }
        let next = depth + 1;
        let span = expression.span.clone();
        let kind = match &expression.kind {
            Kind::Value(value) => HirExprKind::Literal(literal(value)?),
            Kind::Literal(..) => {
                // Keep source-token literal validation on the reference path until that path
                // can preserve token offsets and materialize compiler-owned inputs.
                let value = super::evaluate_with_programs(
                    expression,
                    self.program,
                    &|_| None,
                    &|_, _, _, _| Err(ErrorKind::InvalidReflection),
                )
                .ok()?;
                HirExprKind::Literal(literal(&value)?)
            }
            Kind::Local(name, _) => HirExprKind::Local(*locals.get(name)?),
            Kind::Attribute(key, values) => {
                let args = values
                    .iter()
                    .map(|value| {
                        Some(HirExpr {
                            span: span.clone(),
                            kind: HirExprKind::Literal(literal(value.as_ref()?)?),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                return self.call(ProgramKey::Attribute(*key), args, span, next);
            }
            Kind::Call {
                target,
                parameter_count,
                arguments,
            } => {
                // Reordering effects or materializing omitted defaults needs separate coverage.
                if arguments.len() != *parameter_count
                    || !arguments
                        .iter()
                        .enumerate()
                        .all(|(index, (slot, _))| index == *slot)
                {
                    return None;
                }
                let args = arguments
                    .iter()
                    .map(|(_, arg)| self.expression(arg, locals, next))
                    .collect::<Option<Vec<_>>>()?;
                return self.call(ProgramKey::Callable(*target), args, span, next);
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
            Kind::Invoke(intrinsic, arguments) => HirExprKind::Call {
                target: HirCallTarget::Intrinsic(hook(*intrinsic)?.into()),
                arguments: arguments
                    .iter()
                    .map(|arg| self.expression(arg, locals, next))
                    .collect::<Option<Vec<_>>>()?,
                effects: Vec::new(),
            },
            Kind::Mutate(place, value)
                if place.fields.is_empty()
                    && matches!(&value.kind, Kind::Invoke(
                        Intrinsic::BuilderAppend | Intrinsic::BuilderAppendChar,
                        arguments,
                    ) if matches!(arguments.first(), Some(Expression {
                        kind: Kind::Local(receiver, _), ..
                    }) if *receiver == place.name)) =>
            {
                // Nieve IR already writes these intrinsics' results back to the receiver.
                return self.expression(value, locals, next);
            }
            Kind::Mutate(place, value) if place.fields.is_empty() => HirExprKind::Block {
                statements: vec![HirStmt::Assign {
                    place: HirPlace {
                        local: *locals.get(&place.name)?,
                        fields: Vec::new(),
                    },
                    value: self.expression(value, locals, next)?,
                }],
                tail: None,
            },
            _ => return None,
        };
        Some(HirExpr { span, kind })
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
            Statement::For(..) => return None,
        })
    }

    fn call(
        &mut self,
        key: ProgramKey,
        arguments: Vec<HirExpr>,
        span: Range<usize>,
        depth: u16,
    ) -> Option<HirExpr> {
        let symbol = if let Some(&symbol) = self.symbols.get(&key) {
            symbol
        } else {
            let program = (self.program)(key).ok()?;
            if program.parameters.len() != arguments.len() {
                return None;
            }
            let symbol = Name::new(&format!("comptime{}", self.symbols.len()));
            self.symbols.insert(key, symbol);
            let mut locals = HashMap::new();
            let parameters = program
                .parameters
                .iter()
                .map(|parameter| HirParam {
                    name: parameter.name.map(|name| self.local(name, &mut locals)),
                    label: None,
                    mutable: false,
                    default: None,
                })
                .collect();
            let body = self.expression(&program.body, &mut locals, depth)?;
            self.functions.push(function(symbol, parameters, body));
            symbol
        };
        Some(HirExpr {
            span,
            kind: HirExprKind::Call {
                target: HirCallTarget::Function {
                    symbol,
                    mutable: Vec::new(),
                    parameter_count: arguments.len(),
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
        } => {
            let signed = if *negative {
                -i128::try_from(*magnitude).ok()?
            } else {
                i128::try_from(*magnitude).ok()?
            };
            HirLiteral::Int(i64::try_from(signed).ok()?.to_string().into())
        }
        Value::String(value) => HirLiteral::String(value.as_str().into()),
        Value::Char(value) => HirLiteral::Char(*value),
        _ => return None,
    })
}

fn hook(intrinsic: Intrinsic) -> Option<&'static str> {
    Some(match intrinsic {
        Intrinsic::BuilderNew => "string_builder.new",
        Intrinsic::BuilderAppend => "string_builder.append",
        Intrinsic::BuilderAppendChar => "string_builder.append_char",
        Intrinsic::BuilderBuild => "string_builder.build",
        Intrinsic::Concatenate => "string.concat",
        Intrinsic::EqualString => "string.equals",
        Intrinsic::LessInt64 => "int64.less_than",
        Intrinsic::DivideInt64 => "int64.divide",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(kind: Kind) -> Expression {
        Expression { span: 0..0, kind }
    }

    fn string(value: &str) -> Expression {
        term(Kind::Value(Value::String(value.into())))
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
}
