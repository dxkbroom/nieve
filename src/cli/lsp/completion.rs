use super::ProbeArgs;

/// Request completion candidates from a fresh language server
#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve lsp completion examples/syntax/valid/function_syntax.nv 2:7",
        help = "Complete the local parameter input from the prefix in"
    ),
    example(
        "nieve lsp completion examples/syntax/valid/function_syntax.nv 6:8",
        help = "Complete the function identity from the prefix ide"
    ),
    example(
        "nieve lsp completion examples/syntax/valid/function_syntax.nv 6:16",
        help = "Suggest the external argument label value at the call site"
    )
)]
pub(super) struct Completion {
    #[usage(flatten)]
    probe: ProbeArgs,
}

impl Completion {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::Completion)
    }
}
