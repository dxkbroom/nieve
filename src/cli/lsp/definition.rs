use super::ProbeArgs;

/// Request the definition location from a fresh language server
#[derive(usage_rs::Args)]
#[usage(
    visible_alias = "goto-definition",
    alias = "go-to-definition",
    example(
        "nieve lsp goto-definition examples/syntax/valid/function_syntax.nv 6:5",
        help = "Find the declaration of identity"
    ),
    example(
        "nieve lsp definition examples/syntax/valid/function_syntax.nv 2:5",
        help = "Find where the parameter input is declared"
    ),
    example(
        "nieve lsp definition examples/syntax/valid/function_syntax.nv 6:14",
        help = "Jump from the argument label value to its declaration"
    )
)]
pub(super) struct Definition {
    #[usage(flatten)]
    probe: ProbeArgs,
}

impl Definition {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::Definition)
    }
}
