mod ast;
mod check;
mod completion;
mod lsp;
mod tree;

use std::{path::Path, process::ExitCode};

use ast::Ast;
use check::Check;
use completion::Completion;
use lsp::Lsp;
use tree::Tree;

/// Inspect and check Nieve source code
///
/// The playground can inspect concrete syntax and report syntax diagnostics.
#[derive(usage_rs::Cli)]
#[usage(bin = "nieve", version, arg_required_else_help, completion)]
pub(crate) struct Cli {
    #[usage(subcommand)]
    command: Commands,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    /// Print the concrete syntax tree
    Tree(Tree),
    /// Print the frontend abstract syntax tree
    Ast(Ast),
    /// Report syntax diagnostics
    Check(Check),
    /// Start or query the language server
    Lsp(Lsp),
    /// Print a shell completion script
    Completion(Completion),
}

impl Cli {
    pub(crate) fn run(self) -> ExitCode {
        match self.dispatch() {
            Ok(status) => status,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::from(2)
            }
        }
    }

    fn dispatch(self) -> Result<ExitCode, String> {
        match self.command {
            Commands::Tree(command) => command.run()?,
            Commands::Ast(command) => command.run(),
            Commands::Check(command) => return command.run(),
            Commands::Lsp(command) => command.run()?,
            Commands::Completion(command) => command.run(),
        }
        Ok(ExitCode::SUCCESS)
    }
}

fn parse_file(path: &Path) -> Result<(String, nieve_frontend::ParsedSource), String> {
    let source =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let parsed =
        nieve_frontend::parse(&source).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((source, parsed))
}
