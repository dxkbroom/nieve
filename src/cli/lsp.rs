mod completion;
mod declaration;
mod definition;
mod hover;
mod inlay_hints;
mod references;
mod rename;
mod signature_help;
mod start;
mod symbols;

use std::path::{Path, PathBuf};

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
    ),
    example(
        "nieve lsp symbols examples/syntax/valid/function_syntax.nv",
        help = "List functions and parameters from the terminal"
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
    Declaration(declaration::Declaration),
    Completion(completion::Completion),
    References(references::References),
    Symbols(symbols::Symbols),
    Rename(rename::Rename),
    InlayHints(inlay_hints::InlayHints),
    SignatureHelp(signature_help::SignatureHelp),
}

impl Lsp {
    pub(super) fn run(self) -> Result<(), String> {
        match self.command {
            Commands::Start(command) => command.run(),
            Commands::Hover(command) => command.run(),
            Commands::Definition(command) => command.run(),
            Commands::Declaration(command) => command.run(),
            Commands::Completion(command) => command.run(),
            Commands::References(command) => command.run(),
            Commands::Symbols(command) => command.run(),
            Commands::Rename(command) => command.run(),
            Commands::InlayHints(command) => command.run(),
            Commands::SignatureHelp(command) => command.run(),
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
        run(method, &self.file, Some(&self.position))
    }
}

#[derive(usage_rs::Args)]
struct FileArgs {
    /// Nieve source file to open from disk
    file: PathBuf,
}

impl FileArgs {
    fn run(self, method: Query) -> Result<(), String> {
        run(method, &self.file, None)
    }
}

fn run(method: Query, file: &Path, position: Option<&str>) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let response = nieve_lsp::query(&executable, method, file, position)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let output = serde_json::to_string_pretty(&response).map_err(|error| error.to_string())?;
    println!("{output}");
    Ok(())
}
