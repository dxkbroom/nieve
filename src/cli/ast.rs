use std::path::PathBuf;

/// Print the frontend abstract syntax tree
///
/// Print the declarations and expressions lowered from one source file, with their source spans.
#[derive(usage_rs::Args)]
#[usage(example("nieve ast main.nv", help = "Inspect what the frontend will analyze"))]
pub(super) struct Ast {
    /// Nieve source file
    file: PathBuf,
}

impl Ast {
    pub(super) fn run(self) {
        println!("ast file={:?}", self.file);
    }
}
