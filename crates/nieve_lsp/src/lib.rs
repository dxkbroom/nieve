mod core_cache;
mod position;
mod probe;
mod server;

pub use probe::{Query, query};
pub use server::serve_stdio;

const DECLARATION_METHOD: &str = "nieve/declaration";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
