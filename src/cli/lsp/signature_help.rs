use super::ProbeArgs;

/// Request signature help from a fresh language server
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve lsp signature-help examples/syntax/valid/function_syntax.nv 6:16",
    help = "Inspect identity's parameters at a call site"
))]
pub(super) struct SignatureHelp {
    #[usage(flatten)]
    probe: ProbeArgs,
}

impl SignatureHelp {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::SignatureHelp)
    }
}
