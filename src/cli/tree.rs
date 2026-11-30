use std::path::PathBuf;

/// Print the concrete syntax tree
///
/// Print the Tree-sitter parse of one source file, including error and missing nodes.
#[derive(usage_rs::Args)]
#[usage(example("nieve tree main.nv", help = "Inspect how the source was parsed"))]
pub(super) struct Tree {
    /// Nieve source file
    file: PathBuf,
}

impl Tree {
    pub(super) fn run(self) {
        println!("tree file={:?}", self.file);
    }
}
