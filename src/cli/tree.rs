use std::path::PathBuf;

use crate::source;

/// Print the concrete syntax tree
///
/// Print the Tree-sitter parse of one source file, including error and missing nodes.
#[derive(usage_rs::Args)]
#[usage(example("nieve tree main.nv", help = "Inspect how the source was parsed"))]
pub(super) struct Tree {
    /// Nieve source file
    file: PathBuf,
    /// Print the compact Tree-sitter S-expression
    #[usage(long)]
    sexp: bool,
}

impl Tree {
    pub(super) fn run(self) -> Result<(), String> {
        let (snapshot, file) = source::load_file(&self.file)?;
        let parsed = snapshot.parse(file);
        if self.sexp {
            println!("{}", parsed.syntax_tree());
        } else {
            print!("{}", parsed.pretty_tree(&snapshot.text(file)));
        }
        Ok(())
    }
}
