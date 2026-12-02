use super::ProbeArgs;

/// Rename a symbol and its references in the module
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve lsp rename examples/syntax/valid/function_syntax.nv 6:5 identity2",
    help = "Rename identity and its references"
))]
pub(super) struct Rename {
    #[usage(flatten)]
    probe: ProbeArgs,
    /// Replacement identifier
    new_name: String,
}

impl Rename {
    pub(super) fn run(self) -> Result<(), String> {
        self.probe.run(nieve_lsp::Query::Rename {
            new_name: self.new_name,
        })
    }
}
