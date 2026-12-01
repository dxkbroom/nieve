use super::ProbeArgs;

/// Request declaration and reference locations from a fresh language server
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve lsp references examples/syntax/valid/function_syntax.nv 6:5",
    help = "List the declaration and call sites of identity"
))]
pub(super) struct References {
    #[usage(flatten)]
    probe: ProbeArgs,
}

impl References {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::References {
            include_declaration: true,
        })
    }
}
