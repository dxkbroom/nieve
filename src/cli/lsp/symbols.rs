use super::FileArgs;

/// List the functions and parameters declared in a source file
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve lsp symbols examples/syntax/valid/function_syntax.nv",
    help = "List functions and their parameters"
))]
pub(super) struct Symbols {
    #[usage(flatten)]
    file: FileArgs,
    /// Return a flat symbol list instead of nested symbols
    #[usage(long)]
    flat: bool,
}

impl Symbols {
    pub(super) fn run(self) -> Result<(), String> {
        self.file.run(nieve_lsp::Query::DocumentSymbol {
            hierarchical: !self.flat,
        })
    }
}
