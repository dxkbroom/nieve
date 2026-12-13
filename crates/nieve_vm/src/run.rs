//! Run a compiled FuseVM chunk with the same [`Host`] the tree interpreter uses.
//!
//! Host calls park via `request_halt` and are answered synchronously in the driver
//! loop (D3). Fuel maps to `Op::FuelCheck`; depth is approximated by FuseVM's
//! frame stack length.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use fusevm::{Frame, NumOp, VM, VMResult, Value};
use nieve_analysis::db::{CallableKey, Host, RunError, RunLimits, RunValue};
use nieve_ir::HirFunction;
use nieve_ir::ir::{IrBinaryOp, IrModule};
use nieve_ir::lower_function;

use crate::chunk::{
    CallDescriptor, CompiledChunk, NV_FIELD, NV_HOST_CALL, NV_LIST_GET, NV_LIST_LEN, NV_MATCH_TAG,
    NV_NUMERIC, NV_RECORD, NV_VARIANT, NV_WIDE_UINT, NumericExtension, lower_module,
};

#[derive(Default)]
struct PendingHost {
    descriptor: usize,
    args: Vec<Value>,
}

/// Compile HIR functions into a chunk.
pub fn compile_functions(functions: &[HirFunction]) -> Result<CompiledChunk, RunError> {
    let module = IrModule {
        functions: functions.iter().map(lower_function).collect(),
    };
    let compiled = lower_module(&module).map_err(|error| RunError::Unsupported {
        function: error.function.map(|symbol| {
            functions
                .iter()
                .find(|function| function.symbol.as_str() == symbol)
                .map_or(symbol, |function| function.name.to_string())
        }),
    })?;
    Ok(compiled)
}

/// Run `entry` on `compiled` with `arguments` already converted to FuseVM values.
pub fn run_compiled(
    compiled: &CompiledChunk,
    entry: &str,
    arguments: Vec<RunValue>,
    host: &mut dyn Host,
    host_keys: &HashMap<String, CallableKey>,
    limits: RunLimits,
) -> Result<RunValue, RunError> {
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
    let descriptors = compiled.descriptors.clone();
    let wide = Arc::new(Mutex::new(Vec::new()));
    let wide_for_handler = Arc::clone(&wide);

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
        NV_NUMERIC | NV_WIDE_UINT => {
            let result = match (id, descriptors.get(payload)) {
                (NV_NUMERIC, Some(CallDescriptor::Numeric(extension))) => {
                    let right = vm.pop();
                    let left = vm.pop();
                    numeric_extension(*extension, left, right, &wide_for_handler)
                }
                (NV_WIDE_UINT, Some(CallDescriptor::WideUInt(value))) => {
                    wide_unsigned(*value, &mut wide_for_handler.lock().unwrap())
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
        NV_MATCH_TAG => {
            let tag = match vm.pop() {
                Value::Str(s) => (*s).clone(),
                other => other.as_str_cow().into_owned(),
            };
            let scrut = vm.pop();
            let matched = variant_tag(&scrut).as_deref() == Some(tag.as_str());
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
            let tag = match vm.pop() {
                Value::Str(s) => (*s).clone(),
                other => other.as_str_cow().into_owned(),
            };
            vm.push(make_variant(tag, fields));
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
        vm.push(to_fuse_value(argument)?);
    }
    vm.frames.push(Frame {
        return_ip: compiled.chunk.ops.len(),
        stack_base: vm.stack.len().saturating_sub(argc),
        slots: Vec::new(),
        entry_ip: Some(entry_ip),
    });
    vm.ip = entry_ip;

    loop {
        if vm.frames.len() as u16 > limits.depth {
            return Err(RunError::Limit("depth"));
        }
        match vm.run() {
            VMResult::Ok(value) => return from_fuse_value(&value, &wide.lock().unwrap()),
            VMResult::Halted => {
                if vm.take_budget() {
                    return Err(RunError::Limit("fuel"));
                }
                if let Some(error) = fail.lock().unwrap().take() {
                    return Err(error);
                }
                let request = pending.lock().unwrap().take();
                if let Some(PendingHost { descriptor, args }) = request {
                    let descriptor = compiled.descriptors.get(descriptor).ok_or_else(|| {
                        RunError::Failed(format!("bad host descriptor {descriptor}"))
                    })?;
                    let result = match descriptor {
                        CallDescriptor::Host { target } => {
                            let key = host_keys.get(target).ok_or_else(|| {
                                RunError::Host(format!("no host binding for `{target}`"))
                            })?;
                            let run_args = {
                                let wide = wide.lock().unwrap();
                                args.iter()
                                    .map(|value| from_fuse_value(value, &wide))
                                    .collect::<Result<Vec<_>, _>>()?
                            };
                            let value = host.call(key, run_args).map_err(RunError::Host)?;
                            to_fuse_value(&value)?
                        }
                        CallDescriptor::Intrinsic { name } => {
                            run_intrinsic(name, &args).map_err(RunError::Failed)?
                        }
                        CallDescriptor::Numeric(_) | CallDescriptor::WideUInt(_) => {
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

fn invalid_numeric_value() -> RunError {
    RunError::Failed("invalid numeric operand".into())
}

fn numeric_extension(
    extension: NumericExtension,
    left: Value,
    right: Value,
    wide: &Mutex<Vec<u64>>,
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
            let mut wide = wide.lock().unwrap();
            let left = unsigned_operand(left, &wide)?;
            let right = unsigned_operand(right, &wide)?;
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
            wide_unsigned(result, &mut wide)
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
fn wide_unsigned(value: u64, wide: &mut Vec<u64>) -> Result<Value, RunError> {
    if let Ok(signed) = i64::try_from(value) {
        return Ok(Value::Int(signed));
    }
    let id = u32::try_from(wide.len()).map_err(|_| RunError::Limit("value size"))?;
    wide.push(value);
    Ok(Value::Obj(id))
}

fn unsigned_operand(value: Value, wide: &[u64]) -> Result<u64, RunError> {
    match value {
        Value::Int(value) => u64::try_from(value).map_err(|_| invalid_numeric_value()),
        Value::Obj(id) => wide
            .get(id as usize)
            .copied()
            .ok_or_else(invalid_numeric_value),
        _ => Err(invalid_numeric_value()),
    }
}

fn checked_int(value: Option<i64>) -> Value {
    match value {
        Some(value) => make_variant("Some".into(), vec![(String::new(), Value::Int(value))]),
        None => make_variant("None".into(), Vec::new()),
    }
}

fn run_intrinsic(name: &str, args: &[Value]) -> Result<Value, String> {
    match (name, args) {
        ("string.concat", [Value::Str(a), Value::Str(b)]) => {
            Ok(Value::Str(std::sync::Arc::new(format!("{a}{b}"))))
        }
        ("string.concat", [a, b]) => Ok(Value::Str(std::sync::Arc::new(format!(
            "{}{}",
            a.as_str_cow(),
            b.as_str_cow()
        )))),
        ("list_len", _) | ("list_get", _) => Err(format!("intrinsic `{name}` should be sync")),
        _ => Err(format!("unknown intrinsic `{name}`")),
    }
}

fn make_variant(tag: String, fields: Vec<(String, Value)>) -> Value {
    let mut items = vec![Value::Str(std::sync::Arc::new(tag))];
    for (label, value) in fields {
        items.push(Value::Str(std::sync::Arc::new(label)));
        items.push(value);
    }
    Value::Array(std::sync::Arc::new(items))
}

fn make_record(type_name: String, fields: Vec<(String, Value)>) -> Value {
    let mut items = vec![Value::Str(std::sync::Arc::new(format!(
        "record:{type_name}"
    )))];
    for (name, value) in fields {
        items.push(Value::Str(std::sync::Arc::new(name)));
        items.push(value);
    }
    Value::Array(std::sync::Arc::new(items))
}

fn variant_tag(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => items.first().map(|v| v.as_str_cow().into_owned()),
        _ => None,
    }
}

fn field_get(base: &Value, name: &str) -> Value {
    match base {
        Value::Array(items) => {
            let position = name
                .strip_prefix('_')
                .and_then(|index| index.parse::<usize>().ok());
            let mut index = 1;
            while index + 1 < items.len() {
                let label = items[index].as_str_cow();
                if label == name || (label.is_empty() && position == Some((index - 1) / 2)) {
                    return items[index + 1].clone();
                }
                index += 2;
            }
            Value::Undef
        }
        Value::Hash(map) => map.get(name).cloned().unwrap_or(Value::Undef),
        _ => Value::Undef,
    }
}

fn to_fuse_value(value: &RunValue) -> Result<Value, RunError> {
    Ok(match value {
        RunValue::Unit => Value::Undef,
        RunValue::Bool(v) => Value::Bool(*v),
        RunValue::Int(v) => Value::Int(*v),
        RunValue::Float(v) => Value::Float(*v),
        RunValue::String(v) => Value::Str(std::sync::Arc::new(v.clone())),
        RunValue::List(items) => Value::Array(std::sync::Arc::new(
            items
                .iter()
                .map(to_fuse_value)
                .collect::<Result<Vec<_>, _>>()?,
        )),
        RunValue::Record { name, fields } => make_record(
            name.clone(),
            fields
                .iter()
                .map(|(field, value)| Ok((field.clone(), to_fuse_value(value)?)))
                .collect::<Result<Vec<_>, RunError>>()?,
        ),
        RunValue::Variant { name, arguments } => make_variant(
            name.clone(),
            arguments
                .iter()
                .map(|(label, value)| {
                    Ok((label.clone().unwrap_or_default(), to_fuse_value(value)?))
                })
                .collect::<Result<Vec<_>, RunError>>()?,
        ),
        RunValue::Map(_) | RunValue::Other(_) => {
            return Err(RunError::InvalidEntry(
                "argument cannot be passed to the VM runner".into(),
            ));
        }
    })
}

fn from_fuse_value(value: &Value, wide: &[u64]) -> Result<RunValue, RunError> {
    Ok(match value {
        Value::Undef => RunValue::Unit,
        Value::Bool(v) => RunValue::Bool(*v),
        Value::Int(v) => RunValue::Int(*v),
        Value::Obj(id) => {
            let magnitude = wide.get(*id as usize).ok_or_else(invalid_numeric_value)?;
            RunValue::Other(format!(
                "Integer {{ negative: false, magnitude: {magnitude} }}"
            ))
        }
        Value::Float(v) => RunValue::Float(*v),
        Value::Str(v) => RunValue::String((**v).clone()),
        Value::Array(items) => {
            if let Some(Value::Str(tag)) = items.first() {
                let tag = tag.as_str();
                if let Some(name) = tag.strip_prefix("record:") {
                    let mut fields = Vec::new();
                    let mut index = 1;
                    while index + 1 < items.len() {
                        let field = items[index].as_str_cow().into_owned();
                        fields.push((field, from_fuse_value(&items[index + 1], wide)?));
                        index += 2;
                    }
                    return Ok(RunValue::Record {
                        name: name.to_owned(),
                        fields,
                    });
                }
                // Variant encoding: [tag, label, value, ...]
                if items.len() != 1 || items.iter().skip(1).any(|v| matches!(v, Value::Str(_))) {
                    let mut arguments = Vec::new();
                    let mut index = 1;
                    while index < items.len() {
                        if index + 1 < items.len() && matches!(&items[index], Value::Str(_)) {
                            let label = items[index].as_str_cow().into_owned();
                            let label = if label.is_empty() { None } else { Some(label) };
                            arguments.push((label, from_fuse_value(&items[index + 1], wide)?));
                            index += 2;
                        } else {
                            arguments.push((None, from_fuse_value(&items[index], wide)?));
                            index += 1;
                        }
                    }
                    return Ok(RunValue::Variant {
                        name: tag.to_owned(),
                        arguments,
                    });
                }
            }
            RunValue::List(
                items
                    .iter()
                    .map(|value| from_fuse_value(value, wide))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        Value::Status(code) => RunValue::Int(i64::from(*code)),
        other => RunValue::Other(format!("{other:?}")),
    })
}
