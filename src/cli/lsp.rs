mod probe;

use probe::Probe;

/// Start or query the language server
#[derive(usage_rs::Args)]
pub(super) struct Lsp {
    #[usage(subcommand)]
    command: Commands,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    /// Start the language server over stdio
    Start,
    /// Request hover information from a fresh language server
    Hover(Probe),
    /// Request the definition location from a fresh language server
    Definition(Probe),
}

impl Lsp {
    pub(super) fn run(self) -> Result<(), String> {
        match self.command {
            Commands::Start => nieve_lsp::serve_stdio().map_err(|error| error.to_string()),
            Commands::Hover(probe) => probe.run(nieve_lsp::Query::Hover),
            Commands::Definition(probe) => probe.run(nieve_lsp::Query::Definition),
        }
    }
}
