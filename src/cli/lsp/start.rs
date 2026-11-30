/// Start the language server over stdio
#[derive(usage_rs::Args)]
#[usage(example("nieve lsp start", help = "Speak LSP over stdin and stdout"))]
pub(super) struct Start;

impl Start {
    pub(super) fn run(self) -> Result<(), String> {
        nieve_lsp::serve_stdio().map_err(|error| error.to_string())
    }
}
