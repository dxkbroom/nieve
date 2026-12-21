//! Run a compiled FuseVM chunk with operations supplied by a [`Host`].
//!
//! Host calls park via `request_halt` and are answered synchronously in the driver
//! loop (D3). Fuel maps to `Op::FuelCheck`; depth is enforced by FuseVM's
//! frame stack length.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use fusevm::{Frame, NumOp, VM, VMResult, Value};
use nieve_ir::HirFunction;
use nieve_ir::execution::{
    AssertionReport, CallableKey, ExecutionFailure, ExecutionLocation, Host, RunError, RunLimits,
    RunValue,
};
use nieve_ir::intrinsic::Intrinsic;
use nieve_ir::ir::{AssertionKind, AssertionSite, IrBinaryOp, IrModule};
use nieve_ir::lower_function;

use crate::chunk::{
    CallDescriptor, CompiledChunk, FUNCTION_TAG, MAP_TAG, NV_BEGIN_CATCH, NV_COLLECTION_GET,
    NV_COLLECTION_PUSH, NV_DEPTH_CHECK, NV_END_CATCH, NV_FIELD, NV_FUNCTION_INDEX, NV_HOST_CALL,
    NV_IS_OMITTED, NV_LIST_GET, NV_LIST_LEN, NV_MATCH_FAILURE, NV_MATCH_TAG, NV_NUMERIC,
    NV_PATTERN_EQUALS, NV_RECORD, NV_SCALAR_OBJECT, NV_STORE_FIELD, NV_THROW, NV_VARIANT,
    NumericExtension, OMITTED_TAG, REPORT_TAG, ScalarObject, lower_module,
};

#[derive(Default)]
struct PendingHost {
    descriptor: usize,
    args: Vec<Value>,
}

struct ActiveCatch {
    ip: usize,
    frame_depth: usize,
    stack_height: usize,
}

/// Compile HIR functions into a chunk.
pub fn compile_functions(functions: &[HirFunction]) -> Result<CompiledChunk, RunError> {
    let mut origins = HashMap::new();
    let module = IrModule {
        functions: functions
            .iter()
            .flat_map(|function| {
                let lowered = lower_function(function);
                for (index, callable) in lowered.iter().enumerate() {
                    let display_name = if index == 0 {
                        function.name.to_string()
                    } else {
                        format!("lambda in {}", function.name)
                    };
                    origins.insert(callable.name.to_string(), display_name);
                }
                lowered
            })
            .collect(),
    };
    let compiled = lower_module(&module).map_err(|error| RunError::Unsupported {
        reason: error.message,
        function: error
            .function
            .map(|symbol| origins.remove(&symbol).unwrap_or(symbol)),
    })?;
    Ok(compiled)
}

type CompilerQuery<'a> = dyn FnMut(usize, Vec<RunValue>) -> Result<RunValue, RunError> + 'a;

/// Host bindings, compiler capabilities and source information for an execution.
pub enum RunEnvironment<'a> {
    Runtime {
        host: &'a mut dyn Host,
        host_keys: &'a HashMap<String, CallableKey>,
        sources: &'a HashMap<String, (usize, &'a str)>,
    },
    Compiler {
        query: &'a mut CompilerQuery<'a>,
    },
}

/// Run `entry` on `compiled` with `arguments` already converted to FuseVM values.
pub fn run_compiled(
    compiled: &CompiledChunk,
    entry: &str,
    arguments: Vec<RunValue>,
    environment: RunEnvironment<'_>,
    limits: RunLimits,
) -> Result<RunValue, ExecutionFailure> {
    let mut location = None;
    run(
        compiled,
        entry,
        arguments,
        environment,
        limits,
        &mut location,
    )
    .map_err(|error| ExecutionFailure { error, location })
}

fn run(
    compiled: &CompiledChunk,
    entry: &str,
    arguments: Vec<RunValue>,
    mut environment: RunEnvironment<'_>,
    limits: RunLimits,
    location: &mut Option<ExecutionLocation>,
) -> Result<RunValue, RunError> {
    let compiler_execution = matches!(environment, RunEnvironment::Compiler { .. });
    let name_idx = *compiled
        .entries
        .get(entry)
        .ok_or_else(|| RunError::MissingEntry(entry.to_owned()))?;
    let entry_ip = compiled
        .chunk
        .find_sub(name_idx)
        .ok_or_else(|| RunError::MissingEntry(entry.to_owned()))?;

    let pending: Arc<Mutex<Option<PendingHost>>> = Arc::new(Mutex::new(None));
    let fail: Arc<Mutex<Option<RunError>>> = Arc::new(Mutex::new(None));
    let pending_h = Arc::clone(&pending);
    let fail_h = Arc::clone(&fail);
    let handlers = Arc::new(Mutex::new(Vec::<ActiveCatch>::new()));
    let handlers_for_extension = Arc::clone(&handlers);
    let thrown = Arc::new(Mutex::new(None));
    let thrown_for_extension = Arc::clone(&thrown);
    let descriptors = compiled.descriptors.clone();
    let objects = Arc::new(Mutex::new(Vec::new()));
    let objects_for_handler = Arc::clone(&objects);

    let mut vm = VM::new(compiled.chunk.clone());
    vm.set_fuel(Some(u64::from(limits.fuel)));
    vm.set_numeric_hook(Arc::new(|op, a, b| match (op, a, b) {
        (NumOp::Add | NumOp::Sub | NumOp::Mul | NumOp::Neg, Value::Int(_), _)
        | (NumOp::Add | NumOp::Sub | NumOp::Mul, _, Value::Int(_)) => {
            Err("integer overflow".into())
        }
        (NumOp::Div | NumOp::Mod, Value::Int(_), Value::Int(0)) => Err("division by zero".into()),
        _ => Err("non-numeric operand".into()),
    }));

    let pending_for_handler = Arc::clone(&pending_h);
    let fail_for_handler = Arc::clone(&fail_h);
    vm.set_extension_wide_handler(Box::new(move |vm, id, payload| match id {
        NV_FUNCTION_INDEX => {
            let function = vm.pop();
            if let Value::Array(values) = &function
                && let [
                    Value::Status(FUNCTION_TAG),
                    Value::Int(index),
                    captures @ ..,
                ] = values.as_slice()
                && let Ok(index) = u16::try_from(*index)
                && let Some(entry_ip) = vm.chunk.find_sub(index)
                && let Some(stack_base) = vm.stack.len().checked_sub(payload)
            {
                vm.stack.extend(captures.iter().cloned());
                vm.frames.push(Frame {
                    return_ip: vm.ip,
                    stack_base,
                    slots: Vec::new(),
                    entry_ip: Some(entry_ip),
                });
                vm.ip = entry_ip;
                return;
            }
            *fail_for_handler.lock().unwrap() =
                Some(RunError::Failed("invalid function value".into()));
            vm.request_halt();
        }
        NV_DEPTH_CHECK => {
            if vm.frames.len() > usize::from(limits.depth) {
                *fail_for_handler.lock().unwrap() = Some(RunError::Limit("depth"));
                vm.request_halt();
            }
        }
        NV_NUMERIC | NV_SCALAR_OBJECT => {
            let result = match (id, descriptors.get(payload)) {
                (NV_NUMERIC, Some(CallDescriptor::Numeric(extension))) => {
                    let right = vm.pop();
                    let left = vm.pop();
                    numeric_extension(*extension, left, right, &objects_for_handler)
                }
                (NV_SCALAR_OBJECT, Some(CallDescriptor::ScalarObject(value))) => {
                    alloc_scalar(value.clone(), &mut objects_for_handler.lock().unwrap())
                }
                _ => Err(RunError::Failed(format!(
                    "bad numeric descriptor {payload}"
                ))),
            };
            match result {
                Ok(value) => vm.push(value),
                Err(error) => {
                    *fail_for_handler.lock().unwrap() = Some(error);
                    vm.request_halt();
                }
            }
        }
        NV_BEGIN_CATCH => match descriptors.get(payload) {
            Some(CallDescriptor::Catch { ip }) => {
                handlers_for_extension.lock().unwrap().push(ActiveCatch {
                    ip: *ip,
                    frame_depth: vm.frames.len(),
                    stack_height: vm.stack.len(),
                });
            }
            _ => {
                *fail_for_handler.lock().unwrap() =
                    Some(RunError::Failed(format!("bad catch descriptor {payload}")));
                vm.request_halt();
            }
        },
        NV_END_CATCH => {
            handlers_for_extension.lock().unwrap().pop();
        }
        NV_THROW => {
            *thrown_for_extension.lock().unwrap() = Some(vm.pop());
            vm.request_halt();
        }
        NV_HOST_CALL => {
            let argc = payload >> 24;
            let descriptor = payload & 0x00FF_FFFF;
            let mut args = Vec::with_capacity(argc);
            for _ in 0..argc {
                args.push(vm.pop());
            }
            args.reverse();
            *pending_for_handler.lock().unwrap() = Some(PendingHost { descriptor, args });
            vm.request_halt();
        }
        NV_PATTERN_EQUALS => {
            let right = vm.pop();
            let left = vm.pop();
            let equal = match (&left, &right) {
                (Value::Obj(left), Value::Obj(right)) => {
                    let objects = objects_for_handler.lock().unwrap();
                    objects
                        .get(*left as usize)
                        .zip(objects.get(*right as usize))
                        .is_some_and(|(left, right)| left == right)
                }
                _ => left == right,
            };
            vm.push(Value::Bool(equal));
        }
        NV_MATCH_FAILURE => {
            *fail_for_handler.lock().unwrap() =
                Some(RunError::Failed("no match arm matched".into()));
            vm.request_halt();
        }
        NV_IS_OMITTED => {
            let value = vm.pop();
            vm.push(Value::Bool(matches!(value, Value::Status(OMITTED_TAG))));
        }
        NV_COLLECTION_PUSH => {
            let item = vm.pop();
            let list = vm.pop();
            if let Value::Array(items) = list
                && !matches!(items.first(), Some(Value::Status(_)))
            {
                let mut items = items.as_ref().clone();
                items.push(item);
                vm.push(Value::array(items));
            } else {
                *fail_for_handler.lock().unwrap() =
                    Some(RunError::Failed("invalid collection receiver".into()));
                vm.request_halt();
            }
        }
        NV_COLLECTION_GET => {
            let index = vm.pop();
            let list = vm.pop();
            let value = match (list, index) {
                (Value::Array(items), Value::Int(index))
                    if !matches!(items.first(), Some(Value::Status(_))) =>
                {
                    usize::try_from(index)
                        .ok()
                        .and_then(|index| items.get(index).cloned())
                }
                _ => {
                    *fail_for_handler.lock().unwrap() = Some(RunError::Failed(
                        "invalid collection receiver or index".into(),
                    ));
                    vm.request_halt();
                    return;
                }
            };
            vm.push(match value {
                Some(value) => make_variant("Some".into(), vec![(String::new(), value)]),
                None => make_variant("None".into(), Vec::new()),
            });
        }
        NV_LIST_LEN => {
            let list = vm.pop();
            let len = match list {
                Value::Array(items) => items.len() as i64,
                _ => 0,
            };
            vm.push(Value::Int(len));
        }
        NV_LIST_GET => {
            let index = vm.pop().to_int();
            let list = vm.pop();
            let value = match list {
                Value::Array(items) => items.get(index as usize).cloned().unwrap_or(Value::Undef),
                _ => Value::Undef,
            };
            vm.push(value);
        }
        NV_FIELD => {
            let name = match vm.pop() {
                Value::Str(s) => (*s).clone(),
                other => other.as_str_cow().into_owned(),
            };
            let base = vm.pop();
            let value = field_get(&base, &name);
            vm.push(value);
        }
        NV_STORE_FIELD => {
            let value = vm.pop();
            let name = vm.pop();
            let base = vm.pop();
            match field_store(base, &name.as_str_cow(), value) {
                Ok(updated) => vm.push(updated),
                Err(error) => {
                    *fail_for_handler.lock().unwrap() = Some(error);
                    vm.request_halt();
                }
            }
        }
        NV_MATCH_TAG => {
            let owner = vm.pop();
            let tag = vm.pop();
            let scrutinee = vm.pop();
            let name = tag.as_str_cow();
            let expected = if let Value::Str(owner) = &owner {
                Some(owner.as_str())
            } else {
                None
            };
            let matched = variant_tag(&scrutinee).is_some_and(|(tag, actual)| {
                tag == name && (expected.is_none() || actual.is_none() || expected == actual)
            });
            vm.push(Value::Bool(matched));
        }
        NV_VARIANT => {
            let field_count = payload;
            let mut fields = Vec::new();
            for _ in 0..field_count {
                let value = vm.pop();
                let label = match vm.pop() {
                    Value::Str(s) => (*s).clone(),
                    other => other.as_str_cow().into_owned(),
                };
                fields.push((label, value));
            }
            fields.reverse();
            let owner = match vm.pop() {
                Value::Str(owner) => Some(owner),
                _ => None,
            };
            let tag = match vm.pop() {
                Value::Str(s) => (*s).clone(),
                other => other.as_str_cow().into_owned(),
            };
            vm.push(make_typed_variant(tag, owner, fields));
        }
        NV_RECORD => {
            let field_count = payload >> 16;
            let mut fields = Vec::new();
            for _ in 0..field_count {
                let value = vm.pop();
                let name = match vm.pop() {
                    Value::Str(s) => (*s).clone(),
                    other => other.as_str_cow().into_owned(),
                };
                fields.push((name, value));
            }
            fields.reverse();
            let type_name = match vm.pop() {
                Value::Str(s) => (*s).clone(),
                other => other.as_str_cow().into_owned(),
            };
            vm.push(make_record(type_name, fields));
        }
        _ => {
            *fail_for_handler.lock().unwrap() =
                Some(RunError::Failed(format!("unknown VM extension {id}")));
            vm.request_halt();
        }
    }));

    // Mimic `Op::Call`: push args, then a frame whose return lands past the
    // chunk so `ReturnValue` finishes the run.
    let argc = arguments.len();
    for argument in &arguments {
        vm.push(to_fuse_value(
            argument,
            &mut objects.lock().unwrap(),
            compiler_execution,
        )?);
    }
    vm.frames.push(Frame {
        return_ip: compiled.chunk.ops.len(),
        stack_base: vm.stack.len().saturating_sub(argc),
        slots: Vec::new(),
        entry_ip: Some(entry_ip),
    });
    vm.ip = entry_ip;

    let mut soft_failure = None;
    loop {
        if vm.frames.len() > usize::from(limits.depth) {
            return Err(RunError::Limit("depth"));
        }
        let result = vm.run();
        *location = compiled.location(vm.ip.saturating_sub(1)).cloned();
        match result {
            VMResult::Ok(value) => {
                return match soft_failure {
                    Some(report) => Err(RunError::Assertion(Box::new(report))),
                    None => {
                        let value = if compiled.writeback_entries.contains(entry) {
                            match &value {
                                Value::Array(values) => values.first().ok_or_else(|| {
                                    RunError::Failed("missing entry return value".into())
                                })?,
                                _ => {
                                    return Err(RunError::Failed(
                                        "invalid writeback return".into(),
                                    ));
                                }
                            }
                        } else {
                            &value
                        };
                        from_fuse_value(value, &objects.lock().unwrap(), compiler_execution)
                    }
                };
            }
            VMResult::Halted => {
                if vm.take_budget() {
                    return Err(RunError::Limit("fuel"));
                }
                if let Some(error) = fail.lock().unwrap().take() {
                    return Err(error);
                }
                if let Some(value) = thrown.lock().unwrap().take() {
                    let handler = handlers.lock().unwrap().pop();
                    if let Some(handler) = handler {
                        vm.frames.truncate(handler.frame_depth);
                        vm.stack.truncate(handler.stack_height);
                        vm.push(value);
                        vm.ip = handler.ip;
                        vm.clear_halt();
                        continue;
                    }
                    return Err(throw_error(report_error(&value).unwrap_or(&value)));
                }
                let request = pending.lock().unwrap().take();
                if let Some(PendingHost { descriptor, args }) = request {
                    let descriptor = compiled.descriptors.get(descriptor).ok_or_else(|| {
                        RunError::Failed(format!("bad host descriptor {descriptor}"))
                    })?;
                    let result = match descriptor {
                        CallDescriptor::Host { target } => {
                            let RunEnvironment::Runtime {
                                host, host_keys, ..
                            } = &mut environment
                            else {
                                return Err(RunError::Host(format!(
                                    "runtime host call unavailable at compile time: {target}"
                                )));
                            };
                            let key = host_keys.get(target).ok_or_else(|| {
                                RunError::Host(format!("no host binding for `{target}`"))
                            })?;
                            let run_args = {
                                let objects = objects.lock().unwrap();
                                args.iter()
                                    .map(|value| from_fuse_value(value, &objects, false))
                                    .collect::<Result<Vec<_>, _>>()?
                            };
                            let value = host.call(key, run_args).map_err(RunError::Host)?;
                            to_fuse_value(&value, &mut objects.lock().unwrap(), false)?
                        }
                        CallDescriptor::CompilerQuery { site } => {
                            let RunEnvironment::Compiler { query } = &mut environment else {
                                return Err(RunError::Failed(
                                    "compiler query unavailable in this execution".into(),
                                ));
                            };
                            let values = {
                                let objects = objects.lock().unwrap();
                                args.iter()
                                    .map(|value| from_fuse_value(value, &objects, true))
                                    .collect::<Result<Vec<_>, _>>()?
                            };
                            let result = query(*site, values)?;
                            to_fuse_value(&result, &mut objects.lock().unwrap(), true)?
                        }
                        CallDescriptor::Intrinsic(
                            intrinsic @ (Intrinsic::ReportNew
                            | Intrinsic::ReportEnsure
                            | Intrinsic::ReportUnwrap
                            | Intrinsic::ReportError
                            | Intrinsic::ReportChangeContext
                            | Intrinsic::ReportAttach
                            | Intrinsic::ReportAttachOpaque),
                        ) => run_report_intrinsic(*intrinsic, args)?,
                        CallDescriptor::Intrinsic(intrinsic) => {
                            run_value_intrinsic(*intrinsic, args, &mut objects.lock().unwrap())?
                        }
                        CallDescriptor::Assertion { function, site } => {
                            let values = {
                                let objects = objects.lock().unwrap();
                                args.iter()
                                    .map(|value| from_fuse_value(value, &objects, false))
                                    .collect::<Result<Vec<_>, _>>()?
                            };
                            if let Some(report) = assertion_report(
                                site,
                                match &environment {
                                    RunEnvironment::Runtime { sources, .. } => {
                                        sources.get(function).copied()
                                    }
                                    RunEnvironment::Compiler { .. } => None,
                                },
                                &values,
                            )? {
                                if !site.soft {
                                    return Err(RunError::Assertion(Box::new(report)));
                                }
                                soft_failure.get_or_insert(report);
                            }
                            Value::Undef
                        }
                        CallDescriptor::Numeric(_)
                        | CallDescriptor::ScalarObject(_)
                        | CallDescriptor::Catch { .. } => {
                            return Err(RunError::Failed(
                                "numeric extension parked as a host call".into(),
                            ));
                        }
                        CallDescriptor::Function { name } => {
                            return Err(RunError::Failed(format!(
                                "dynamic function call `{name}` is not parked"
                            )));
                        }
                    };
                    vm.push(result);
                    vm.clear_halt();
                } else {
                    return Err(RunError::Failed("VM halted without a host request".into()));
                }
            }
            VMResult::Error(message) => {
                if message.contains("overflow") {
                    return Err(RunError::Arithmetic("integer overflow"));
                }
                if message.contains("division") || message.contains("div") {
                    return Err(RunError::Arithmetic("division by zero"));
                }
                return Err(RunError::Failed(message));
            }
        }
    }
}

fn assertion_report(
    site: &AssertionSite,
    source: Option<(usize, &str)>,
    values: &[RunValue],
) -> Result<Option<AssertionReport>, RunError> {
    let (offset, text) = source.unwrap_or((0, ""));
    let operand = |index: usize| {
        let span = site.argument_spans.get(index)?;
        text.get((offset + span.start)..(offset + span.end))
            .map(|value| value.trim().to_owned())
    };
    let message = |value: Option<&RunValue>| match value {
        Some(RunValue::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => None,
    };
    let mut report = AssertionReport {
        message: None,
        condition: None,
        left: None,
        right: None,
        detail: None,
        span: (offset + site.span.start)..(offset + site.span.end),
    };
    match site.kind {
        AssertionKind::Condition => {
            report.message = message(values.first());
            report.condition = operand(0);
            let operands = values
                .iter()
                .skip(1)
                .map(|value| format!("  {}", crate::format::debug_value(value, false)))
                .collect::<Vec<_>>();
            if !operands.is_empty() {
                report.detail = Some(operands.join("\n"));
            }
        }
        AssertionKind::Equality { want_equal } => {
            let [left, right] = values else {
                return Err(RunError::Failed(
                    "invalid equality assertion operands".into(),
                ));
            };
            let Some((left, right, detail)) =
                crate::format::equality_failure(left, right, want_equal)
            else {
                return Ok(None);
            };
            report.message = Some(
                if want_equal {
                    "values are not equal"
                } else {
                    "values are equal"
                }
                .into(),
            );
            report.left = operand(0).map(|source| (source, left));
            report.right = operand(1).map(|source| (source, right));
            report.detail = Some(detail);
        }
        AssertionKind::Fail => {
            if let Some(RunValue::String(message)) = values.first() {
                report.message = Some(message.clone());
            }
        }
        AssertionKind::MissingThrow => report.message = Some("expected a throw".into()),
    }
    Ok(Some(report))
}

fn report_parts(value: &Value) -> Option<(&Value, &Value, &Value)> {
    let Value::Array(fields) = value else {
        return None;
    };
    let [Value::Status(REPORT_TAG), error, cause, attachments] = fields.as_slice() else {
        return None;
    };
    Some((error, cause, attachments))
}

fn report_error(value: &Value) -> Option<&Value> {
    report_parts(value).map(|(error, _, _)| error)
}

fn make_report(error: Value, cause: Value, attachments: Value) -> Value {
    Value::array(vec![Value::Status(REPORT_TAG), error, cause, attachments])
}

fn run_report_intrinsic(intrinsic: Intrinsic, arguments: Vec<Value>) -> Result<Value, RunError> {
    let fresh =
        |error: &Value, cause: Value| make_report(error.clone(), cause, Value::array(Vec::new()));
    match (intrinsic, arguments.as_slice()) {
        (Intrinsic::ReportNew, [error]) => Ok(fresh(error, Value::Undef)),
        (Intrinsic::ReportEnsure, [value]) if report_error(value).is_some() => Ok(value.clone()),
        (Intrinsic::ReportEnsure, [error]) => Ok(fresh(error, Value::Undef)),
        (Intrinsic::ReportUnwrap, [value]) => Ok(report_error(value).unwrap_or(value).clone()),
        (Intrinsic::ReportError, [value]) => {
            report_error(value).cloned().ok_or_else(invalid_report)
        }
        (Intrinsic::ReportChangeContext, [prior, error]) if report_error(prior).is_some() => {
            Ok(fresh(error, prior.clone()))
        }
        (Intrinsic::ReportAttach | Intrinsic::ReportAttachOpaque, [prior, attachment]) => {
            let Some((error, cause, Value::Array(attachments))) = report_parts(prior) else {
                return Err(invalid_report());
            };
            let mut attachments = (**attachments).clone();
            attachments.push(Value::array(vec![
                Value::Bool(intrinsic == Intrinsic::ReportAttachOpaque),
                attachment.clone(),
            ]));
            Ok(make_report(
                error.clone(),
                cause.clone(),
                Value::array(attachments),
            ))
        }
        _ => Err(invalid_report()),
    }
}

fn invalid_report() -> RunError {
    RunError::Failed("invalid report operation".into())
}

fn throw_error(value: &Value) -> RunError {
    if let (Value::Str(message), Value::Int(start), Value::Int(length)) = (
        field_get(value, "message"),
        field_get(value, "start"),
        field_get(value, "length"),
    ) && start >= 0
        && length >= 0
    {
        return RunError::ThrownRange {
            message: message.as_ref().clone(),
            start: start as usize,
            length: length as usize,
        };
    }
    let message = match value {
        Value::Str(message) => Some(message.as_ref().clone()),
        Value::Array(items) => match items.as_slice() {
            [
                Value::Status(VARIANT_TAG),
                Value::Str(tag),
                _,
                _,
                Value::Str(detail),
            ] => Some(format!("{tag}: {detail}")),
            [Value::Status(RECORD_TAG | VARIANT_TAG), Value::Str(tag), ..] => {
                Some(tag.as_ref().clone())
            }
            _ => None,
        },
        _ => None,
    };
    RunError::Thrown(message)
}

fn invalid_numeric_value() -> RunError {
    RunError::Failed("invalid numeric operand".into())
}

fn numeric_extension(
    extension: NumericExtension,
    left: Value,
    right: Value,
    objects: &Mutex<Vec<ScalarObject>>,
) -> Result<Value, RunError> {
    use IrBinaryOp::*;
    match extension {
        NumericExtension::Signed(op) => {
            let (Value::Int(left), Value::Int(right)) = (left, right) else {
                return Err(invalid_numeric_value());
            };
            match op {
                Div | Rem if right == 0 => Err(RunError::Arithmetic("division by zero")),
                Div => left
                    .checked_div(right)
                    .map(Value::Int)
                    .ok_or(RunError::Arithmetic("integer overflow")),
                Rem => left
                    .checked_rem(right)
                    .map(Value::Int)
                    .ok_or(RunError::Arithmetic("integer overflow")),
                WrappingAdd => Ok(Value::Int(left.wrapping_add(right))),
                WrappingSub => Ok(Value::Int(left.wrapping_sub(right))),
                WrappingMul => Ok(Value::Int(left.wrapping_mul(right))),
                CheckedAdd => Ok(checked_int(left.checked_add(right))),
                CheckedSub => Ok(checked_int(left.checked_sub(right))),
                CheckedMul => Ok(checked_int(left.checked_mul(right))),
                _ => Err(invalid_numeric_value()),
            }
        }
        NumericExtension::Unsigned(op, max) => {
            let mut objects = objects.lock().unwrap();
            let left = unsigned_operand(left, &objects)?;
            let right = unsigned_operand(right, &objects)?;
            let result = match op {
                Add => left.checked_add(right),
                Sub => left.checked_sub(right),
                Mul => left.checked_mul(right),
                Div if right == 0 => return Err(RunError::Arithmetic("division by zero")),
                Div => left.checked_div(right),
                Eq => return Ok(Value::Bool(left == right)),
                Lt => return Ok(Value::Bool(left < right)),
                _ => return Err(invalid_numeric_value()),
            };
            let result = result
                .filter(|value| *value <= max)
                .ok_or(RunError::Arithmetic("integer overflow"))?;
            wide_unsigned(result, &mut objects)
        }
        NumericExtension::FloatDivide => {
            let (Value::Float(left), Value::Float(right)) = (left, right) else {
                return Err(invalid_numeric_value());
            };
            Ok(Value::Float(left / right))
        }
    }
}

// Ordinary unsigned integers fit in the VM's Int value. Values above i64::MAX keep
// their bits behind an object handle so an erased host parameter can distinguish them.
fn wide_unsigned(value: u64, objects: &mut Vec<ScalarObject>) -> Result<Value, RunError> {
    if let Ok(signed) = i64::try_from(value) {
        return Ok(Value::Int(signed));
    }
    alloc_scalar(ScalarObject::WideUInt(value), objects)
}

fn alloc_scalar(value: ScalarObject, objects: &mut Vec<ScalarObject>) -> Result<Value, RunError> {
    let id = u32::try_from(objects.len()).map_err(|_| RunError::Limit("value size"))?;
    objects.push(value);
    Ok(Value::Obj(id))
}

fn unsigned_operand(value: Value, objects: &[ScalarObject]) -> Result<u64, RunError> {
    match value {
        Value::Int(value) => u64::try_from(value).map_err(|_| invalid_numeric_value()),
        Value::Obj(id) => match objects.get(id as usize) {
            Some(ScalarObject::WideUInt(value)) => Ok(*value),
            _ => Err(invalid_numeric_value()),
        },
        _ => Err(invalid_numeric_value()),
    }
}

fn checked_int(value: Option<i64>) -> Value {
    match value {
        Some(value) => make_variant("Some".into(), vec![(String::new(), Value::Int(value))]),
        None => make_variant("None".into(), Vec::new()),
    }
}

fn run_value_intrinsic(
    intrinsic: Intrinsic,
    arguments: Vec<Value>,
    objects: &mut Vec<ScalarObject>,
) -> Result<Value, RunError> {
    let arguments = arguments
        .iter()
        .map(|value| from_fuse_value(value, objects, false))
        .collect::<Result<Vec<_>, _>>()?;
    let result = crate::intrinsic::execute(intrinsic, &arguments)?;
    to_fuse_value(&result, objects, false)
}

// Status values cannot be produced by guest code. They distinguish aggregate layouts
// from ordinary lists, including lists whose first element happens to be a string.
const VARIANT_TAG: i32 = 0;
const RECORD_TAG: i32 = 1;

fn make_variant(tag: String, fields: Vec<(String, Value)>) -> Value {
    make_typed_variant(tag, None, fields)
}

fn make_typed_variant(
    tag: String,
    owner: Option<Arc<String>>,
    fields: Vec<(String, Value)>,
) -> Value {
    let mut items = vec![
        Value::Status(VARIANT_TAG),
        Value::str(tag),
        owner.map_or(Value::Undef, Value::Str),
    ];
    for (label, value) in fields {
        items.push(Value::str(label));
        items.push(value);
    }
    Value::array(items)
}

fn make_record(type_name: String, fields: Vec<(String, Value)>) -> Value {
    make_aggregate(RECORD_TAG, type_name, fields)
}

fn make_aggregate(kind: i32, name: String, fields: Vec<(String, Value)>) -> Value {
    let mut items = vec![Value::Status(kind), Value::Str(Arc::new(name))];
    for (label, value) in fields {
        items.push(Value::Str(Arc::new(label)));
        items.push(value);
    }
    Value::array(items)
}

fn variant_tag(value: &Value) -> Option<(&str, Option<&str>)> {
    match value {
        Value::Array(items) => match items.as_slice() {
            [Value::Status(VARIANT_TAG), Value::Str(tag), owner, ..] => {
                let owner = match owner {
                    Value::Str(owner) => Some(owner.as_str()),
                    _ => None,
                };
                Some((tag.as_str(), owner))
            }
            [Value::Status(RECORD_TAG), Value::Str(tag), ..] => Some((tag.as_str(), None)),
            _ => None,
        },
        _ => None,
    }
}

fn field_get(base: &Value, name: &str) -> Value {
    match base {
        Value::Array(items) => {
            let fields = match items.as_slice() {
                [Value::Status(RECORD_TAG), Value::Str(_), fields @ ..]
                | [Value::Status(VARIANT_TAG), Value::Str(_), _, fields @ ..] => fields,
                _ => return Value::Undef,
            };
            let position = name
                .strip_prefix('_')
                .and_then(|index| index.parse::<usize>().ok());
            fields
                .as_chunks::<2>()
                .0
                .iter()
                .enumerate()
                .find_map(|(index, field)| {
                    let label = field[0].as_str_cow();
                    (label == name || (label.is_empty() && position == Some(index)))
                        .then(|| field[1].clone())
                })
                .unwrap_or(Value::Undef)
        }
        Value::Hash(map) => map.get(name).cloned().unwrap_or(Value::Undef),
        _ => Value::Undef,
    }
}

fn field_store(mut base: Value, name: &str, value: Value) -> Result<Value, RunError> {
    let invalid = || RunError::Failed(format!("invalid assignment to field `{name}`"));
    let Value::Array(items) = &mut base else {
        return Err(invalid());
    };
    let fields = match Arc::make_mut(items).as_mut_slice() {
        [Value::Status(RECORD_TAG), Value::Str(_), fields @ ..]
        | [Value::Status(VARIANT_TAG), Value::Str(_), _, fields @ ..] => fields,
        _ => return Err(invalid()),
    };
    let (fields, _) = fields.as_chunks_mut::<2>();
    let field = fields
        .iter_mut()
        .find(|field| field[0].as_str_cow() == name)
        .ok_or_else(invalid)?;
    field[1] = value;
    Ok(base)
}

fn to_fuse_value(
    value: &RunValue,
    objects: &mut Vec<ScalarObject>,
    compiler: bool,
) -> Result<Value, RunError> {
    Ok(match value {
        RunValue::Unit => Value::Undef,
        RunValue::Bool(v) => Value::Bool(*v),
        RunValue::Int(v) => Value::Int(*v),
        RunValue::UInt(v) => wide_unsigned(*v, objects)?,
        RunValue::WideInteger {
            negative,
            magnitude,
        } => alloc_scalar(
            ScalarObject::WideInteger {
                negative: *negative,
                magnitude: *magnitude,
            },
            objects,
        )?,
        RunValue::Char(v) => alloc_scalar(ScalarObject::Char(*v), objects)?,
        RunValue::Bytes(v) => alloc_scalar(ScalarObject::Bytes(v.clone()), objects)?,
        RunValue::Float(v) => Value::Float(*v),
        RunValue::String(v) => Value::Str(std::sync::Arc::new(v.clone())),
        RunValue::List(items) => Value::Array(std::sync::Arc::new(
            items
                .iter()
                .map(|item| to_fuse_value(item, objects, compiler))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        RunValue::Record { name, fields } => make_record(
            name.clone(),
            fields
                .iter()
                .map(|(field, value)| Ok((field.clone(), to_fuse_value(value, objects, compiler)?)))
                .collect::<Result<Vec<_>, RunError>>()?,
        ),
        RunValue::Variant {
            owner,
            name,
            arguments,
        } => {
            let owner = owner.as_ref().map(|owner| Arc::new(owner.clone()));
            make_typed_variant(
                name.to_owned(),
                owner,
                arguments
                    .iter()
                    .map(|(label, value)| {
                        Ok((
                            label.clone().unwrap_or_default(),
                            to_fuse_value(value, objects, compiler)?,
                        ))
                    })
                    .collect::<Result<Vec<_>, RunError>>()?,
            )
        }
        RunValue::Map(entries) => {
            let mut values = Vec::with_capacity(1 + 2 * entries.len());
            values.push(Value::Status(MAP_TAG));
            for (key, value) in entries {
                values.push(to_fuse_value(key, objects, compiler)?);
                values.push(to_fuse_value(value, objects, compiler)?);
            }
            Value::array(values)
        }
        RunValue::CompilerHandle(handle) if compiler => {
            alloc_scalar(ScalarObject::CompilerHandle(*handle), objects)?
        }
        RunValue::CompilerHandle(_) | RunValue::Other(_) => {
            return Err(RunError::InvalidEntry(
                "argument cannot be passed to the VM runner".into(),
            ));
        }
    })
}

fn from_fuse_value(
    value: &Value,
    objects: &[ScalarObject],
    compiler: bool,
) -> Result<RunValue, RunError> {
    Ok(match value {
        Value::Undef => RunValue::Unit,
        Value::Bool(v) => RunValue::Bool(*v),
        Value::Int(v) => RunValue::Int(*v),
        Value::Obj(id) => {
            let object = objects
                .get(*id as usize)
                .ok_or_else(invalid_numeric_value)?;
            match object {
                ScalarObject::CompilerHandle(handle) if compiler => {
                    RunValue::CompilerHandle(*handle)
                }
                ScalarObject::CompilerHandle(_) => {
                    return Err(RunError::Failed(
                        "compiler value unavailable at runtime".into(),
                    ));
                }
                ScalarObject::WideUInt(value) => RunValue::UInt(*value),
                ScalarObject::WideInteger {
                    negative,
                    magnitude,
                } => RunValue::WideInteger {
                    negative: *negative,
                    magnitude: *magnitude,
                },
                ScalarObject::Char(value) => RunValue::Char(*value),
                ScalarObject::Bytes(value) => RunValue::Bytes(value.clone()),
            }
        }
        Value::Float(v) => RunValue::Float(*v),
        Value::Str(v) => RunValue::String((**v).clone()),
        Value::Array(items) => match items.as_slice() {
            [Value::Status(FUNCTION_TAG), Value::Int(_), ..] => RunValue::Other("function".into()),
            [Value::Status(REPORT_TAG), error, _, _] => RunValue::Variant {
                owner: None,
                name: "Issued".into(),
                arguments: vec![(None, from_fuse_value(error, objects, compiler)?)],
            },
            [Value::Status(MAP_TAG), entries @ ..] => RunValue::Map(
                entries
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[key, value]| {
                        Ok((
                            from_fuse_value(key, objects, compiler)?,
                            from_fuse_value(value, objects, compiler)?,
                        ))
                    })
                    .collect::<Result<Vec<_>, RunError>>()?,
            ),
            [Value::Status(RECORD_TAG), Value::Str(name), fields @ ..] => RunValue::Record {
                name: name.as_ref().clone(),
                fields: fields
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|field| {
                        Ok((
                            field[0].as_str_cow().into_owned(),
                            from_fuse_value(&field[1], objects, compiler)?,
                        ))
                    })
                    .collect::<Result<_, RunError>>()?,
            },
            [
                Value::Status(VARIANT_TAG),
                Value::Str(name),
                owner,
                fields @ ..,
            ] => RunValue::Variant {
                owner: match owner {
                    Value::Str(owner) => Some(owner.as_ref().clone()),
                    _ => None,
                },
                name: name.as_ref().clone(),
                arguments: fields
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|field| {
                        let label = field[0].as_str_cow();
                        let label = (!label.is_empty()).then(|| label.into_owned());
                        Ok((label, from_fuse_value(&field[1], objects, compiler)?))
                    })
                    .collect::<Result<_, RunError>>()?,
            },
            _ => RunValue::List(
                items
                    .iter()
                    .map(|value| from_fuse_value(value, objects, compiler))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
        },
        other => RunValue::Other(format!("{other:?}")),
    })
}
