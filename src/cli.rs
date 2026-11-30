mod ast;
mod check;
mod completion;
mod lsp;
mod tree;

use ast::Ast;
use check::Check;
use completion::Completion;
use lsp::Lsp;
use tree::Tree;

/// Inspect and check Nieve source code
///
/// In the playground scaffold, tree, ast, check, and lsp echo their invocation.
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
    /// Report syntax and semantic diagnostics
    Check(Check),
    /// Start the language server over stdio
    Lsp(Lsp),
    /// Print a shell completion script
    Completion(Completion),
}

impl Cli {
    pub(crate) fn run(self) {
        match self.command {
            Commands::Tree(command) => command.run(),
            Commands::Ast(command) => command.run(),
            Commands::Check(command) => command.run(),
            Commands::Lsp(command) => command.run(),
            Commands::Completion(command) => command.run(),
        }
    }
}
