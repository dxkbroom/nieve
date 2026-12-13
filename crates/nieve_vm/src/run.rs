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
use nieve_ir::ir::IrModule;
use nieve_ir::lower_function;

use crate::chunk::{
    CallDescriptor, CompiledChunk, NV_CHECKED_ADD, NV_FIELD, NV_HOST_CALL, NV_INT_DIV, NV_INT_REM,
    NV_LIST_GET, NV_LIST_LEN, NV_MATCH_TAG, NV_RECORD, NV_VARIANT, NV_WRAPPING_ADD, lower_module,
};

#[derive(Default)]
struct PendingHost {
    descriptor: usize,
    args: Vec<Value>,
}

#[derive(Clone)]
enum PendingFail {
    Arithmetic(&'static str),
}

/// Compile HIR functions into a chunk. `host_by_name` maps short callee names
/// (e.g. `println`) to the [`CallableKey`] the Host trait expects.
pub fn compile_functions(
    functions: &[HirFunction],
    host_by_name: &HashMap<String, CallableKey>,
) -> Result<CompiledChunk, RunError> {
    let mut module = IrModule {
        functions: functions.iter().map(lower_function).collect(),
    };
    module
        .functions
        .sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    let mut compiled = lower_module(&module).map_err(|error| RunError::Unsupported {
        function: error.function,
    })?;
    // Rewrite host descriptors that were stored as signature strings into keys,
    // or into intrinsics for known `nv::op` helpers the chunk handler implements.
    for descriptor in &mut compiled.descriptors {
        if let CallDescriptor::Host { target } = descriptor
            && let Some(name) = short_name(target)
        {
            *descriptor = if let Some(key) = host_by_name.get(name) {
                CallDescriptor::Host {
                    target: format!("{}::{}", key.module, key.name),
                }
            } else if is_known_intrinsic(name) {
                CallDescriptor::Intrinsic {
                    name: name.to_owned(),
                }
            } else {
                CallDescriptor::Host {
                    target: name.to_owned(),
                }
            };
        }
    }
    Ok(compiled)
}

fn is_known_intrinsic(name: &str) -> bool {
    matches!(
        name,
        "concat"
            | "wrapping_add"
            | "wrapping_sub"
            | "wrapping_mul"
            | "checked_add"
            | "checked_sub"
            | "checked_mul"
            | "list_len"
            | "list_get"
    )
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
    let fail: Arc<Mutex<Option<PendingFail>>> = Arc::new(Mutex::new(None));
    let pending_h = Arc::clone(&pending);
    let fail_h = Arc::clone(&fail);
    let descriptors = compiled.descriptors.clone();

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
        NV_INT_DIV => {
            let b = vm.pop().to_int();
            let a = vm.pop().to_int();
            match a.checked_div(b) {
                Some(value) => vm.push(Value::Int(value)),
                None => {
                    // b == 0, or i64::MIN by -1, which overflows (a Rust panic with plain /).
                    let what = if b == 0 {
                        "division by zero"
                    } else {
                        "integer overflow"
                    };
                    *fail_for_handler.lock().unwrap() = Some(PendingFail::Arithmetic(what));
                    vm.request_halt();
                }
            }
        }
        NV_INT_REM => {
            let b = vm.pop().to_int();
            let a = vm.pop().to_int();
            match a.checked_rem(b) {
                Some(value) => vm.push(Value::Int(value)),
                None => {
                    // b == 0, or i64::MIN by -1, which overflows (a Rust panic with plain %).
                    let what = if b == 0 {
                        "division by zero"
                    } else {
                        "integer overflow"
                    };
                    *fail_for_handler.lock().unwrap() = Some(PendingFail::Arithmetic(what));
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
        NV_WRAPPING_ADD => {
            let b = vm.pop().to_int();
            let a = vm.pop().to_int();
            vm.push(Value::Int(a.wrapping_add(b)));
        }
        NV_CHECKED_ADD => {
            let b = vm.pop().to_int();
            let a = vm.pop().to_int();
            let value = match a.checked_add(b) {
                Some(sum) => make_variant("Some".into(), vec![("value".into(), Value::Int(sum))]),
                None => make_variant("None".into(), Vec::new()),
            };
            vm.push(value);
        }
        _ => {
            let _ = descriptors;
            vm.push(Value::Undef);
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
            VMResult::Ok(value) => return from_fuse_value(&value),
            VMResult::Halted => {
                if vm.take_budget() {
                    return Err(RunError::Limit("fuel"));
                }
                if let Some(PendingFail::Arithmetic(message)) = fail.lock().unwrap().take() {
                    return Err(RunError::Arithmetic(message));
                }
                let request = pending.lock().unwrap().take();
                if let Some(PendingHost { descriptor, args }) = request {
                    let descriptor = compiled.descriptors.get(descriptor).ok_or_else(|| {
                        RunError::Failed(format!("bad host descriptor {descriptor}"))
                    })?;
                    let result = match descriptor {
                        CallDescriptor::Host { target } => {
                            let key = resolve_host_key(target, host_keys)?;
                            let run_args = args
                                .iter()
                                .map(from_fuse_value)
                                .collect::<Result<Vec<_>, _>>()?;
                            let value = host.call(&key, run_args).map_err(RunError::Host)?;
                            to_fuse_value(&value)?
                        }
                        CallDescriptor::Intrinsic { name } => {
                            run_intrinsic(name, &args).map_err(RunError::Failed)?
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

fn resolve_host_key(
    target: &str,
    host_keys: &HashMap<String, CallableKey>,
) -> Result<CallableKey, RunError> {
    if let Some((module, name)) = target.rsplit_once("::")
        && let Some(key) = host_keys.get(name)
        && key.module == module
    {
        return Ok(key.clone());
    }
    if let Some(key) = host_keys.get(target) {
        return Ok(key.clone());
    }
    if let Some(name) = target.rsplit("::").next()
        && let Some(key) = host_keys.get(name)
    {
        return Ok(key.clone());
    }
    Err(RunError::Host(format!("no host binding for `{target}`")))
}

fn run_intrinsic(name: &str, args: &[Value]) -> Result<Value, String> {
    match (name, args) {
        ("concat", [Value::Str(a), Value::Str(b)]) => {
            Ok(Value::Str(std::sync::Arc::new(format!("{a}{b}"))))
        }
        ("concat", [a, b]) => Ok(Value::Str(std::sync::Arc::new(format!(
            "{}{}",
            a.as_str_cow(),
            b.as_str_cow()
        )))),
        ("wrapping_add", [Value::Int(a), Value::Int(b)]) => Ok(Value::Int(a.wrapping_add(*b))),
        ("wrapping_sub", [Value::Int(a), Value::Int(b)]) => Ok(Value::Int(a.wrapping_sub(*b))),
        ("wrapping_mul", [Value::Int(a), Value::Int(b)]) => Ok(Value::Int(a.wrapping_mul(*b))),
        ("list_len", _) | ("list_get", _) => Err(format!("intrinsic `{name}` should be sync")),
        _ => Err(format!("unknown intrinsic `{name}`")),
    }
}

fn short_name(target: &str) -> Option<&str> {
    if let Some(rest) = target.strip_prefix("fn ") {
        return Some(rest.split_whitespace().next().unwrap_or(rest));
    }
    for token in ["function ", "operation "] {
        if let Some(index) = target.find(token) {
            let rest = &target[index + token.len()..];
            return rest
                .split(|c: char| c == '(' || c == '<' || c.is_whitespace())
                .next();
        }
    }
    None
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
            let mut index = 1;
            while index + 1 < items.len() {
                if items[index].as_str_cow() == name {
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

fn from_fuse_value(value: &Value) -> Result<RunValue, RunError> {
    Ok(match value {
        Value::Undef => RunValue::Unit,
        Value::Bool(v) => RunValue::Bool(*v),
        Value::Int(v) => RunValue::Int(*v),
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
                        fields.push((field, from_fuse_value(&items[index + 1])?));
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
                            arguments.push((label, from_fuse_value(&items[index + 1])?));
                            index += 2;
                        } else {
                            arguments.push((None, from_fuse_value(&items[index])?));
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
                    .map(from_fuse_value)
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        Value::Status(code) => RunValue::Int(i64::from(*code)),
        other => RunValue::Other(format!("{other:?}")),
    })
}
