use super::ProbeArgs;

/// Request hover information from a fresh language server
#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve lsp hover examples/syntax/valid/function_syntax.nv 6:5",
        help = "Inspect the signature of identity at its call site"
    ),
    example(
        "nieve lsp hover examples/syntax/valid/function_syntax.nv 2:5",
        help = "Inspect the local parameter input in the function body"
    ),
    example(
        "nieve lsp hover examples/syntax/valid/function_syntax.nv 1:1",
        help = "Read declaration syntax on the function keyword"
    )
)]
pub(super) struct Hover {
    #[usage(flatten)]
    probe: ProbeArgs,
}

impl Hover {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::Hover)
    }
}
