mod position;
mod probe;
mod server;

pub use probe::{Query, query};
pub use server::serve_stdio;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
