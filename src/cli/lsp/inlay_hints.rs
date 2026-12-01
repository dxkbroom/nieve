use super::FileArgs;

/// Request expected argument type hints from a fresh language server
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve lsp inlay-hints examples/syntax/valid/function_syntax.nv",
    help = "Show expected argument types at call sites"
))]
pub(super) struct InlayHints {
    #[usage(flatten)]
    file: FileArgs,
}

impl InlayHints {
    pub(super) fn run(self) -> Result<(), String> {
        self.file.run(nieve_lsp::Query::InlayHint)
    }
}
