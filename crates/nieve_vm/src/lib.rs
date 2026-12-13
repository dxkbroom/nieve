//! FuseVM backend for Nieve: IR → chunks, and (later) a Host-aware runner.
//!
//! Chunk lowering is stage 3 of the pipeline described in the Nieve IR notes.
//! Execution with host calls lands in `vm/05`.

mod chunk;

pub use chunk::{ChunkLowerError, CompiledChunk, dump_chunk, lower_module, lower_module_to_chunk};
