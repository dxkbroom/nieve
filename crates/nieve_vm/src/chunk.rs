//! Lower Nieve IR to a FuseVM [`Chunk`].
//!
//! Locals become frame slots. User functions become `sub_entries`. Numeric ops
//! are chosen from static types (D5). `FuelCheck` is emitted at function entry
//! and at loop back-edges (already present in IR). Host calls become
//! `ExtendedWide` descriptors that the runner resolves; constructs that still
//! cannot lower return [`ChunkLowerError`].

use std::collections::{HashMap, HashSet};
use std::fmt;

use fusevm::{Chunk, ChunkBuilder, Op, Value};
use nieve_base::Name;
use nieve_ir::execution::ExecutionLocation;
use nieve_ir::hir::{HirCallTarget, HirLiteral};
use nieve_ir::intrinsic::{Intrinsic, IntrinsicImplementation};
use nieve_ir::ir::{AssertionSite, IrBinaryOp, IrFunction, IrModule, IrOp};
use smol_str::SmolStr;

/// Distinguishes map literals from lists, records and variants in the VM.
pub(crate) const MAP_TAG: i32 = 2;
pub(crate) const OMITTED_TAG: i32 = 3;

/// Nieve's extension-op ID block (must stay disjoint from other frontends).
pub const NV_EXT_BASE: u16 = 0x4E00; // 'N' << 8
pub const NV_HOST_CALL: u16 = NV_EXT_BASE;
pub const NV_LIST_LEN: u16 = NV_EXT_BASE + 1;
pub const NV_LIST_GET: u16 = NV_EXT_BASE + 2;
pub const NV_FIELD: u16 = NV_EXT_BASE + 3;
pub const NV_MATCH_TAG: u16 = NV_EXT_BASE + 4;
pub const NV_VARIANT: u16 = NV_EXT_BASE + 5;
pub const NV_RECORD: u16 = NV_EXT_BASE + 6;
pub const NV_NUMERIC: u16 = NV_EXT_BASE + 7;
pub const NV_SCALAR_OBJECT: u16 = NV_EXT_BASE + 8;
pub const NV_BEGIN_CATCH: u16 = NV_EXT_BASE + 9;
pub const NV_END_CATCH: u16 = NV_EXT_BASE + 10;
pub const NV_THROW: u16 = NV_EXT_BASE + 11;
pub const NV_STORE_FIELD: u16 = NV_EXT_BASE + 12;
pub const NV_IS_OMITTED: u16 = NV_EXT_BASE + 13;
pub const NV_PATTERN_EQUALS: u16 = NV_EXT_BASE + 14;
pub const NV_MATCH_FAILURE: u16 = NV_EXT_BASE + 15;
pub const NV_DEPTH_CHECK: u16 = NV_EXT_BASE + 16;
pub const NV_FUNCTION_INDEX: u16 = NV_EXT_BASE + 17;
pub const NV_COLLECTION_PUSH: u16 = NV_EXT_BASE + 18;
pub const NV_COLLECTION_GET: u16 = NV_EXT_BASE + 19;
pub(crate) const FUNCTION_TAG: i32 = 4;
pub(crate) const REPORT_TAG: i32 = 5;

/// Why chunk lowering refused a construct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkLowerError {
    pub function: Option<String>,
    pub message: String,
}

impl fmt::Display for ChunkLowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.function {
            Some(name) => write!(
                f,
                "cannot lower `{name}` to a FuseVM chunk: {}",
                self.message
            ),
            None => write!(f, "cannot lower to a FuseVM chunk: {}", self.message),
        }
    }
}

impl std::error::Error for ChunkLowerError {}

/// A chunk plus the metadata the runner needs to start an entry and resolve
/// host / intrinsic extension ops.
#[derive(Clone, Debug)]
pub struct CompiledChunk {
    pub chunk: Chunk,
    /// Name-pool index of each function, keyed by the IR function name.
    pub entries: HashMap<String, u16>,
    pub writeback_entries: HashSet<String>,
    /// Extension descriptors referenced by `ExtendedWide` ops, in order of
    /// first emission. The runner maps these back to host/`nv::op` calls.
    pub descriptors: Vec<CallDescriptor>,
    pub locations: Vec<InstructionLocation>,
}

#[derive(Clone, Debug)]
pub struct InstructionLocation {
    pub instructions: std::ops::Range<usize>,
    pub source: ExecutionLocation,
}

impl CompiledChunk {
    pub(crate) fn location(&self, ip: usize) -> Option<&ExecutionLocation> {
        let index = self
            .locations
            .partition_point(|location| location.instructions.start <= ip);
        let location = self.locations.get(index.checked_sub(1)?)?;
        location
            .instructions
            .contains(&ip)
            .then_some(&location.source)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallDescriptor {
    /// Bodyless host-package function identified by its linked symbol.
    Host {
        target: String,
    },
    /// Same-module or known user function by name (also has a `sub_entry`).
    Function {
        name: String,
    },
    /// Intrinsic / extended helper.
    Intrinsic(Intrinsic),
    CompilerQuery {
        site: usize,
    },
    Numeric(NumericExtension),
    ScalarObject(ScalarObject),
    Catch {
        ip: usize,
    },
    Assertion {
        function: String,
        site: AssertionSite,
    },
}

/// Values that need to preserve their type across erased calls and container storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScalarObject {
    WideUInt(u64),
    WideInteger { negative: bool, magnitude: u128 },
    CompilerHandle(u32),
    Char(char),
    Bytes(Vec<u8>),
}

/// Arithmetic whose semantics require a Nieve extension instead of a FuseVM opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumericExtension {
    Signed(IrBinaryOp),
    Unsigned(IrBinaryOp, u64),
    FloatDivide,
}

/// Lower every function in `module` into one FuseVM chunk.
pub fn lower_module(module: &IrModule) -> Result<CompiledChunk, ChunkLowerError> {
    lower_module_to_chunk(module)
}

/// Same as [`lower_module`]; kept as an explicit name for call sites.
pub fn lower_module_to_chunk(module: &IrModule) -> Result<CompiledChunk, ChunkLowerError> {
    let mut builder = ChunkBuilder::new();
    builder.set_int_overflow_deopt(true);
    let mut entries = HashMap::new();
    let mut descriptors = Vec::new();
    let mut descriptor_index: HashMap<String, usize> = HashMap::new();
    let mut locations = Vec::new();

    // First pass: intern function names so calls can resolve.
    for function in &module.functions {
        let name = function.name.as_str().to_owned();
        let idx = builder.try_add_name(&name).ok_or_else(|| ChunkLowerError {
            function: Some(name.clone()),
            message: "name pool exhausted".into(),
        })?;
        entries.insert(name, idx);
    }

    // Emit a tiny trampoline that jumps to the first function; patched later if
    // the runner starts at a sub_entry directly.
    let start_jump = builder.emit(Op::Jump(0), 1);

    for function in &module.functions {
        let name = function.name.as_str().to_owned();
        let name_idx = entries[&name];
        let entry_ip = builder.current_pos();
        builder.add_sub_entry(name_idx, entry_ip);
        lower_function(
            &mut builder,
            function,
            &entries,
            &mut descriptors,
            &mut descriptor_index,
            &mut locations,
        )?;
    }

    let end = builder.current_pos();
    builder.patch_jump(start_jump, end);
    // Falling off the trampoline without a call yields unit.
    let unit = builder.add_constant(Value::Undef);
    builder.emit(Op::LoadConst(unit), 1);
    builder.emit(Op::ReturnValue, 1);

    Ok(CompiledChunk {
        chunk: builder.build(),
        entries,
        writeback_entries: module
            .functions
            .iter()
            .filter(|function| function.returns_writebacks)
            .map(|function| function.name.to_string())
            .collect(),
        descriptors,
        locations,
    })
}

fn lower_function(
    builder: &mut ChunkBuilder,
    function: &IrFunction,
    entries: &HashMap<String, u16>,
    descriptors: &mut Vec<CallDescriptor>,
    descriptor_index: &mut HashMap<String, usize>,
    locations: &mut Vec<InstructionLocation>,
) -> Result<(), ChunkLowerError> {
    let mut slots: HashMap<String, u16> = HashMap::new();
    let mut next_slot: u16 = 0;
    let alloc = |name: &str, slots: &mut HashMap<String, u16>, next: &mut u16| -> u16 {
        if let Some(&slot) = slots.get(name) {
            return slot;
        }
        let slot = *next;
        *next = next.saturating_add(1);
        slots.insert(name.to_owned(), slot);
        slot
    };

    for param in &function.parameters {
        alloc(param.as_str(), &mut slots, &mut next_slot);
    }
    // Pre-allocate every local mentioned in the body so phi params and temps
    // share one slot map.
    for block in &function.blocks {
        for local in &block.params {
            alloc(local.name.as_str(), &mut slots, &mut next_slot);
        }
        for op in &block.ops {
            for name in op_names(op) {
                alloc(name.as_str(), &mut slots, &mut next_slot);
            }
        }
    }

    // Move Call arguments (left on the operand stack) into parameter slots.
    for param in function.parameters.iter().rev() {
        let slot = slots[param.as_str()];
        builder.emit(Op::SetSlot(slot), 1);
    }

    builder.emit(Op::ExtendedWide(NV_DEPTH_CHECK, 0), 1);

    // Record slot names for debugging / disassembly consumers.
    let slot_names: Vec<String> = {
        let mut names = vec![String::new(); next_slot as usize];
        for (name, slot) in &slots {
            if let Some(slot_name) = names.get_mut(*slot as usize) {
                *slot_name = name.clone();
            }
        }
        names
    };
    let entry_ip = builder
        .current_pos()
        .saturating_sub(function.parameters.len());
    // `add_sub_entry` already recorded the true entry (before SetSlots). Re-read
    // from the last sub_entry for this function.
    let _ = (entry_ip, &slot_names);

    let mut block_starts: HashMap<u32, usize> = HashMap::new();
    let mut pending_jumps: Vec<(usize, u32)> = Vec::new();
    let mut pending_handlers = Vec::new();

    for block in &function.blocks {
        let start = builder.current_pos();
        block_starts.insert(block.id, start);
        // Bind jump args into block params (passed on the operand stack).
        for param in block.params.iter().rev() {
            let slot = slots[param.name.as_str()];
            builder.emit(Op::SetSlot(slot), 1);
        }
        for (index, op) in block.ops.iter().enumerate() {
            if let IrOp::BeginCatch { handler } = op {
                let id = descriptors.len();
                descriptors.push(CallDescriptor::Catch { ip: 0 });
                pending_handlers.push((id, *handler));
                builder.emit(Op::ExtendedWide(NV_BEGIN_CATCH, id), 1);
                continue;
            }
            let start = builder.current_pos();
            emit_op(
                builder,
                op,
                &slots,
                entries,
                descriptors,
                descriptor_index,
                &mut pending_jumps,
                function.name.as_str(),
            )?;
            let end = builder.current_pos();
            if start < end
                && let Some(Some(span)) = block.spans.get(index)
            {
                locations.push(InstructionLocation {
                    instructions: start..end,
                    source: ExecutionLocation {
                        function: function.name.to_string(),
                        span: span.clone(),
                    },
                });
            }
        }
    }

    for (op_idx, block_id) in pending_jumps {
        let target = *block_starts.get(&block_id).ok_or_else(|| ChunkLowerError {
            function: Some(function.name.as_str().to_owned()),
            message: format!("jump to unknown block bb{block_id}"),
        })?;
        builder.patch_jump(op_idx, target);
    }
    for (id, handler) in pending_handlers {
        let ip = *block_starts.get(&handler).ok_or_else(|| ChunkLowerError {
            function: Some(function.name.to_string()),
            message: format!("catch handler references unknown block bb{handler}"),
        })?;
        descriptors[id] = CallDescriptor::Catch { ip };
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_op(
    builder: &mut ChunkBuilder,
    op: &IrOp,
    slots: &HashMap<String, u16>,
    entries: &HashMap<String, u16>,
    descriptors: &mut Vec<CallDescriptor>,
    descriptor_index: &mut HashMap<String, usize>,
    pending_jumps: &mut Vec<(usize, u32)>,
    function: &str,
) -> Result<(), ChunkLowerError> {
    let slot = |name: Name| -> Result<u16, ChunkLowerError> {
        slots
            .get(name.as_str())
            .copied()
            .ok_or_else(|| ChunkLowerError {
                function: Some(function.to_owned()),
                message: format!("no slot for local {}", name.as_str()),
            })
    };

    match op {
        IrOp::FuelCheck => {
            builder.emit(Op::FuelCheck, 1);
        }
        IrOp::Literal { dest, value } => {
            push_literal(builder, value, entries, descriptors, descriptor_index)?;
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Move { dest, src } => {
            builder.emit(Op::GetSlot(slot(*src)?), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Binary {
            dest,
            op,
            lhs,
            rhs,
            ty,
        } => {
            builder.emit(Op::GetSlot(slot(*lhs)?), 1);
            builder.emit(Op::GetSlot(slot(*rhs)?), 1);
            emit_binary(builder, *op, ty, descriptors, descriptor_index)?;
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Branch {
            cond,
            then_block,
            else_block,
        } => {
            builder.emit(Op::GetSlot(slot(*cond)?), 1);
            let jump_else = builder.emit(Op::JumpIfFalse(0), 1);
            pending_jumps.push((jump_else, *else_block));
            let jump_then = builder.emit(Op::Jump(0), 1);
            pending_jumps.push((jump_then, *then_block));
        }
        IrOp::Jump { block, args } => {
            for arg in args {
                builder.emit(Op::GetSlot(slot(*arg)?), 1);
            }
            let jump = builder.emit(Op::Jump(0), 1);
            pending_jumps.push((jump, *block));
        }
        IrOp::Return { value } => match value {
            Some(name) => {
                builder.emit(Op::GetSlot(slot(*name)?), 1);
                builder.emit(Op::ReturnValue, 1);
            }
            None => {
                builder.emit(Op::Return, 1);
            }
        },
        IrOp::BeginCatch { .. } => unreachable!("catch starts are recorded during block emission"),
        IrOp::MatchFailure => {
            builder.emit(Op::ExtendedWide(NV_MATCH_FAILURE, 0), 1);
        }
        IrOp::EndCatch => {
            builder.emit(Op::ExtendedWide(NV_END_CATCH, 0), 1);
        }
        IrOp::Assertion { site, arguments } => {
            for argument in arguments {
                builder.emit(Op::GetSlot(slot(*argument)?), 1);
            }
            let descriptor = descriptors.len();
            descriptors.push(CallDescriptor::Assertion {
                function: function.to_owned(),
                site: site.clone(),
            });
            builder.emit(
                Op::ExtendedWide(NV_HOST_CALL, (arguments.len() << 24) | descriptor),
                1,
            );
            builder.emit(Op::Pop, 1);
        }
        IrOp::Call { dest, target, args } => {
            for arg in args {
                builder.emit(Op::GetSlot(slot(*arg)?), 1);
            }
            match target {
                HirCallTarget::Function { symbol, .. } => {
                    let name_idx = entries
                        .get(symbol.as_str())
                        .ok_or_else(|| ChunkLowerError {
                            function: Some(function.to_owned()),
                            message: format!("missing linked function `{symbol}`"),
                        })?;
                    builder.emit(Op::Call(*name_idx, args.len() as u8), 1);
                }
                HirCallTarget::Dynamic(local) => {
                    builder.emit(Op::GetSlot(slot(*local)?), 1);
                    builder.emit(Op::ExtendedWide(NV_FUNCTION_INDEX, args.len()), 1);
                }
                HirCallTarget::Host(symbol) => {
                    let id = intern_descriptor(
                        descriptors,
                        descriptor_index,
                        CallDescriptor::Host {
                            target: symbol.to_string(),
                        },
                    );
                    builder.emit(Op::ExtendedWide(NV_HOST_CALL, (args.len() << 24) | id), 1);
                }
                HirCallTarget::CompilerQuery(site) => {
                    let id = intern_descriptor(
                        descriptors,
                        descriptor_index,
                        CallDescriptor::CompilerQuery { site: *site },
                    );
                    builder.emit(Op::ExtendedWide(NV_HOST_CALL, (args.len() << 24) | id), 1);
                }
                HirCallTarget::Intrinsic(hook) => {
                    let unsupported = || ChunkLowerError {
                        function: Some(function.to_owned()),
                        message: format!("unsupported intrinsic `{hook}`"),
                    };
                    let intrinsic = Intrinsic::lookup(hook).ok_or_else(unsupported)?;
                    let extension = match intrinsic {
                        Intrinsic::ListLen => NV_LIST_LEN,
                        Intrinsic::ListGet => NV_LIST_GET,
                        Intrinsic::CollectionPush => NV_COLLECTION_PUSH,
                        Intrinsic::CollectionGet => NV_COLLECTION_GET,
                        Intrinsic::IsOmitted => NV_IS_OMITTED,
                        Intrinsic::PatternEquals => NV_PATTERN_EQUALS,
                        Intrinsic::Throw => NV_THROW,
                        Intrinsic::ReportNew
                        | Intrinsic::ReportEnsure
                        | Intrinsic::ReportUnwrap
                        | Intrinsic::ReportError
                        | Intrinsic::ReportChangeContext
                        | Intrinsic::ReportAttach
                        | Intrinsic::ReportAttachOpaque => NV_HOST_CALL,
                        intrinsic
                            if intrinsic.implementation() == IntrinsicImplementation::Value =>
                        {
                            NV_HOST_CALL
                        }
                        _ => return Err(unsupported()),
                    };
                    let id = intern_descriptor(
                        descriptors,
                        descriptor_index,
                        CallDescriptor::Intrinsic(intrinsic),
                    );
                    builder.emit(Op::ExtendedWide(extension, (args.len() << 24) | id), 1);
                }
                HirCallTarget::Unsupported(signature) => {
                    return Err(ChunkLowerError {
                        function: Some(function.to_owned()),
                        message: format!("unsupported call `{signature}`"),
                    });
                }
            }
            if let Some(dest) = dest {
                builder.emit(Op::SetSlot(slot(*dest)?), 1);
            } else {
                builder.emit(Op::Pop, 1);
            }
        }
        IrOp::Closure {
            dest,
            symbol,
            captures,
        } => {
            let index = entries
                .get(symbol.as_str())
                .ok_or_else(|| ChunkLowerError {
                    function: Some(function.to_owned()),
                    message: format!("missing linked closure `{symbol}`"),
                })?;
            let tag = builder.add_constant(Value::Status(FUNCTION_TAG));
            let index = builder.add_constant(Value::Int(i64::from(*index)));
            builder.emit(Op::LoadConst(tag), 1);
            builder.emit(Op::LoadConst(index), 1);
            for capture in captures {
                builder.emit(Op::GetSlot(slot(*capture)?), 1);
            }
            let count = u16::try_from(captures.len() + 2).map_err(|_| ChunkLowerError {
                function: Some(function.to_owned()),
                message: "closure exceeds the chunk operand limit".into(),
            })?;
            builder.emit(Op::MakeArray(count), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Record {
            dest,
            type_name,
            fields,
        } => {
            let type_name = type_name.clone().unwrap_or_else(|| SmolStr::new_static(""));
            let type_idx = builder.add_constant(Value::Str(std::sync::Arc::new(
                type_name.as_str().to_owned(),
            )));
            builder.emit(Op::LoadConst(type_idx), 1);
            for (name, value) in fields {
                let name_idx =
                    builder.add_constant(Value::Str(std::sync::Arc::new(name.as_str().to_owned())));
                builder.emit(Op::LoadConst(name_idx), 1);
                builder.emit(Op::GetSlot(slot(*value)?), 1);
            }
            builder.emit(Op::ExtendedWide(NV_RECORD, fields.len() << 16), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Variant {
            dest,
            name,
            owner,
            fields,
        } => {
            let tag =
                builder.add_constant(Value::Str(std::sync::Arc::new(name.as_str().to_owned())));
            builder.emit(Op::LoadConst(tag), 1);
            let owner = builder.add_constant(
                owner.map_or(Value::Undef, |owner| Value::str(owner.as_str().to_owned())),
            );
            builder.emit(Op::LoadConst(owner), 1);
            for (label, value) in fields {
                let label = label.map(|n| n.as_str().to_owned()).unwrap_or_default();
                let label_idx = builder.add_constant(Value::Str(std::sync::Arc::new(label)));
                builder.emit(Op::LoadConst(label_idx), 1);
                builder.emit(Op::GetSlot(slot(*value)?), 1);
            }
            builder.emit(Op::ExtendedWide(NV_VARIANT, fields.len()), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Map { dest, entries } => {
            let marker = builder.add_constant(Value::Status(MAP_TAG));
            builder.emit(Op::LoadConst(marker), 1);
            for (key, value) in entries {
                builder.emit(Op::GetSlot(slot(*key)?), 1);
                builder.emit(Op::GetSlot(slot(*value)?), 1);
            }
            let count = u16::try_from(1 + entries.len() * 2).map_err(|_| ChunkLowerError {
                function: Some(function.to_owned()),
                message: "map literal exceeds the chunk operand limit".into(),
            })?;
            builder.emit(Op::MakeArray(count), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::List { dest, items } => {
            for item in items {
                builder.emit(Op::GetSlot(slot(*item)?), 1);
            }
            builder.emit(Op::MakeArray(items.len() as u16), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::StoreField {
            dest,
            base,
            name,
            value,
        } => {
            let name = builder.add_constant(Value::str(name.as_str().to_owned()));
            builder.emit(Op::GetSlot(slot(*base)?), 1);
            builder.emit(Op::LoadConst(name), 1);
            builder.emit(Op::GetSlot(slot(*value)?), 1);
            builder.emit(Op::ExtendedWide(NV_STORE_FIELD, 0), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::Field { dest, base, name } => {
            builder.emit(Op::GetSlot(slot(*base)?), 1);
            let name_idx =
                builder.add_constant(Value::Str(std::sync::Arc::new(name.as_str().to_owned())));
            builder.emit(Op::LoadConst(name_idx), 1);
            builder.emit(Op::ExtendedWide(NV_FIELD, 0), 1);
            builder.emit(Op::SetSlot(slot(*dest)?), 1);
        }
        IrOp::MatchTag {
            scrutinee,
            tag,
            owner,
            then_block,
            else_block,
        } => {
            builder.emit(Op::GetSlot(slot(*scrutinee)?), 1);
            let tag_idx =
                builder.add_constant(Value::Str(std::sync::Arc::new(tag.as_str().to_owned())));
            builder.emit(Op::LoadConst(tag_idx), 1);
            let owner = builder.add_constant(
                owner.map_or(Value::Undef, |owner| Value::str(owner.as_str().to_owned())),
            );
            builder.emit(Op::LoadConst(owner), 1);
            builder.emit(Op::ExtendedWide(NV_MATCH_TAG, 0), 1);
            let jump_else = builder.emit(Op::JumpIfFalse(0), 1);
            pending_jumps.push((jump_else, *else_block));
            let jump_then = builder.emit(Op::Jump(0), 1);
            pending_jumps.push((jump_then, *then_block));
        }
        IrOp::Unsupported(reason) => {
            return Err(ChunkLowerError {
                function: Some(function.to_owned()),
                message: reason.to_string(),
            });
        }
    }
    Ok(())
}

fn emit_binary(
    builder: &mut ChunkBuilder,
    op: IrBinaryOp,
    ty: &SmolStr,
    descriptors: &mut Vec<CallDescriptor>,
    descriptor_index: &mut HashMap<String, usize>,
) -> Result<(), ChunkLowerError> {
    use IrBinaryOp::*;
    let extension = match (ty.as_str(), op) {
        ("UInt64", _) => Some(NumericExtension::Unsigned(op, u64::MAX)),
        ("UInt8", _) => Some(NumericExtension::Unsigned(op, u64::from(u8::MAX))),
        ("Float", Div) => Some(NumericExtension::FloatDivide),
        (
            _,
            Div | Rem | WrappingAdd | WrappingSub | WrappingMul | CheckedAdd | CheckedSub
            | CheckedMul,
        ) => Some(NumericExtension::Signed(op)),
        _ => None,
    };
    if let Some(extension) = extension {
        let id = intern_descriptor(
            descriptors,
            descriptor_index,
            CallDescriptor::Numeric(extension),
        );
        builder.emit(Op::ExtendedWide(NV_NUMERIC, id), 1);
        return Ok(());
    }

    let native = match op {
        Add => Op::Add,
        Sub => Op::Sub,
        Mul => Op::Mul,
        Eq => Op::NumEq,
        Ne => Op::NumNe,
        Lt => Op::NumLt,
        Le => Op::NumLe,
        Gt => Op::NumGt,
        Ge => Op::NumGe,
        _ => unreachable!("arithmetic extension was selected above"),
    };
    builder.emit(native, 1);
    Ok(())
}

fn push_literal(
    builder: &mut ChunkBuilder,
    value: &HirLiteral,
    entries: &HashMap<String, u16>,
    descriptors: &mut Vec<CallDescriptor>,
    descriptor_index: &mut HashMap<String, usize>,
) -> Result<(), ChunkLowerError> {
    match value {
        HirLiteral::Omitted => {
            let marker = builder.add_constant(Value::Status(OMITTED_TAG));
            builder.emit(Op::LoadConst(marker), 1);
        }
        HirLiteral::Function(symbol) => {
            let index = entries
                .get(symbol.as_str())
                .ok_or_else(|| ChunkLowerError {
                    function: None,
                    message: format!("missing linked function value `{symbol}`"),
                })?;
            let function = builder.add_constant(Value::array(vec![
                Value::Status(FUNCTION_TAG),
                Value::Int(i64::from(*index)),
            ]));
            builder.emit(Op::LoadConst(function), 1);
        }
        HirLiteral::Unit => {
            let idx = builder.add_constant(Value::Undef);
            builder.emit(Op::LoadConst(idx), 1);
        }
        HirLiteral::Bool(v) => {
            builder.emit(if *v { Op::LoadTrue } else { Op::LoadFalse }, 1);
        }
        HirLiteral::Int(text) => {
            let n = parse_int(text).ok_or_else(|| ChunkLowerError {
                function: None,
                message: format!("invalid integer literal {text}"),
            })?;
            builder.emit(Op::LoadInt(n), 1);
        }
        HirLiteral::WideUInt(_)
        | HirLiteral::WideInteger { .. }
        | HirLiteral::Char(_)
        | HirLiteral::Bytes(_)
        | HirLiteral::CompilerHandle(_) => {
            let object = match value {
                HirLiteral::CompilerHandle(value) => ScalarObject::CompilerHandle(*value),
                HirLiteral::WideUInt(value) => ScalarObject::WideUInt(*value),
                HirLiteral::WideInteger {
                    negative,
                    magnitude,
                } => ScalarObject::WideInteger {
                    negative: *negative,
                    magnitude: *magnitude,
                },
                HirLiteral::Char(value) => ScalarObject::Char(*value),
                HirLiteral::Bytes(value) => ScalarObject::Bytes(value.clone()),
                _ => unreachable!(),
            };
            let id = intern_descriptor(
                descriptors,
                descriptor_index,
                CallDescriptor::ScalarObject(object),
            );
            builder.emit(Op::ExtendedWide(NV_SCALAR_OBJECT, id), 1);
        }
        HirLiteral::Float(text) => {
            let n: f64 = text.replace('_', "").parse().map_err(|_| ChunkLowerError {
                function: None,
                message: format!("invalid float literal {text}"),
            })?;
            let idx = builder.add_constant(Value::Float(n));
            builder.emit(Op::LoadConst(idx), 1);
        }
        HirLiteral::String(text) => {
            // HIR already holds the decoded value.
            let idx = builder.add_constant(Value::Str(std::sync::Arc::new(text.to_string())));
            builder.emit(Op::LoadConst(idx), 1);
        }
    }
    Ok(())
}

fn parse_int(text: &str) -> Option<i64> {
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    cleaned.parse().ok()
}

fn intern_descriptor(
    descriptors: &mut Vec<CallDescriptor>,
    index: &mut HashMap<String, usize>,
    descriptor: CallDescriptor,
) -> usize {
    let key = match &descriptor {
        CallDescriptor::Host { target } => format!("host:{target}"),
        CallDescriptor::Function { name } => format!("fn:{name}"),
        CallDescriptor::Intrinsic(intrinsic) => format!("intr:{}", intrinsic.hook()),
        CallDescriptor::CompilerQuery { site } => format!("compiler:{site}"),
        CallDescriptor::Numeric(extension) => format!("numeric:{extension:?}"),
        CallDescriptor::ScalarObject(value) => format!("scalar:{value:?}"),
        CallDescriptor::Catch { .. } | CallDescriptor::Assertion { .. } => {
            unreachable!("source-specific descriptors are not interned")
        }
    };
    if let Some(&id) = index.get(&key) {
        return id;
    }
    let id = descriptors.len();
    descriptors.push(descriptor);
    index.insert(key, id);
    id
}

fn op_names(op: &IrOp) -> Vec<Name> {
    match op {
        IrOp::Closure { dest, captures, .. } => std::iter::once(*dest)
            .chain(captures.iter().copied())
            .collect(),
        IrOp::Map { dest, entries } => std::iter::once(*dest)
            .chain(entries.iter().flat_map(|&(key, value)| [key, value]))
            .collect(),

        IrOp::StoreField {
            dest, base, value, ..
        } => vec![*dest, *base, *value],

        IrOp::Literal { dest, .. }
        | IrOp::Binary { dest, .. }
        | IrOp::Record { dest, .. }
        | IrOp::Variant { dest, .. }
        | IrOp::List { dest, .. }
        | IrOp::Field { dest, .. } => vec![*dest],
        IrOp::Move { dest, src } => vec![*dest, *src],
        IrOp::Assertion { arguments, .. } => arguments.clone(),
        IrOp::Call { dest, target, args } => {
            let mut names = args.clone();
            if let HirCallTarget::Dynamic(local) = target {
                names.push(*local);
            }
            if let Some(dest) = dest {
                names.push(*dest);
            }
            names
        }
        IrOp::Branch { cond, .. } => vec![*cond],
        IrOp::Jump { args, .. } => args.clone(),
        IrOp::Return { value } => value.iter().copied().collect(),
        IrOp::MatchTag { scrutinee, .. } => vec![*scrutinee],
        IrOp::FuelCheck
        | IrOp::MatchFailure
        | IrOp::Unsupported(_)
        | IrOp::BeginCatch { .. }
        | IrOp::EndCatch => Vec::new(),
    }
}

/// Textual dump used by chunk snapshot tests (FuseVM's own disassembler).
pub fn dump_chunk(compiled: &CompiledChunk) -> String {
    let mut out = compiled.chunk.disassemble();
    if !compiled.descriptors.is_empty() {
        out.push_str("; descriptors:\n");
        for (index, descriptor) in compiled.descriptors.iter().enumerate() {
            out.push_str(&format!(";   [{index}] {descriptor:?}\n"));
        }
    }
    out
}
