mod completion;
mod definition;
mod hover;
mod start;

use std::path::PathBuf;

use nieve_lsp::Query;

/// Start or query the language server
#[derive(usage_rs::Args)]
#[usage(
    example("nieve lsp start", help = "Launch the server from an editor"),
    example(
        "nieve lsp hover examples/syntax/valid/function_syntax.nv 6:5",
        help = "Query a function signature from the terminal"
    ),
    example(
        "nieve lsp completion examples/syntax/valid/function_syntax.nv 2:7",
        help = "Inspect completion candidates from the terminal"
    )
)]
pub(super) struct Lsp {
    #[usage(subcommand)]
    command: Commands,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    Start(start::Start),
    Hover(hover::Hover),
    Definition(definition::Definition),
    Completion(completion::Completion),
}

impl Lsp {
    pub(super) fn run(self) -> Result<(), String> {
        match self.command {
            Commands::Start(command) => command.run(),
            Commands::Hover(command) => command.run(),
            Commands::Definition(command) => command.run(),
            Commands::Completion(command) => command.run(),
        }
    }
}

#[derive(usage_rs::Args)]
struct ProbeArgs {
    /// Nieve source file to open from disk
    file: PathBuf,
    /// 1-based line and column in LINE:COLUMN form
    position: String,
}

impl ProbeArgs {
    fn run(self, method: Query) -> Result<(), String> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let response = nieve_lsp::query(&executable, method, &self.file, &self.position)
            .map_err(|error| format!("{}: {error}", self.file.display()))?;
        let output = serde_json::to_string_pretty(&response).map_err(|error| error.to_string())?;
        println!("{output}");
        Ok(())
    }
}
