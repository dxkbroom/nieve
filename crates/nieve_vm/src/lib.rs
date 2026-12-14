//! FuseVM backend for Nieve: IR → chunks, and a Host-aware runner.
//!
//! Chunk lowering is stage 3 of the pipeline described in the Nieve IR notes.

mod chunk;
mod run;

pub use chunk::{
    CallDescriptor, ChunkLowerError, CompiledChunk, dump_chunk, lower_module, lower_module_to_chunk,
};
pub use run::{
    ExecutionServices, RunEnvironment, compile_functions, compiler_variant_name,
    compiler_variant_parts, run_compiled,
};

pub use chunk::ScalarObject;
