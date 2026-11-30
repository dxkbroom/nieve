/// Start the language server over stdio
///
/// Serve Language Server Protocol messages over stdin and stdout. Server logs go to stderr.
#[derive(usage_rs::Args)]
#[usage(example("nieve lsp", help = "Launch the server from an editor"))]
pub(super) struct Lsp;

impl Lsp {
    pub(super) fn run(self) {
        println!("lsp");
    }
}
