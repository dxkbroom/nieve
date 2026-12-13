mod ast;
mod check;
mod complete_script;
mod completion;
mod docs;
mod fmt;
mod lint;
mod lsp;
mod run;
mod schema;
mod spec;
mod task;
mod test;
mod tree;

use std::process::ExitCode;

use ast::Ast;
use check::Check;
use complete_script::CompleteScript;
use completion::Completion;
use docs::Docs;
use fmt::Fmt;
use lint::Lint;
use lsp::Lsp;
use run::Run;
use schema::Schema;
use spec::Spec;
use task::Task;
use test::Test;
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
    /// Check sources and run bundled lint rules
    Lint(Lint),
    /// Format Nieve source files
    Fmt(Fmt),
    /// Run a script's entry function
    Run(Run),
    /// List or run tests
    Test(Test),
    /// Print the usage-spec KDL projected from an entry signature
    Spec(Spec),
    /// Complete a script's projected CLI
    Complete(CompleteScript),
    /// Run a `#[cli::command]` task from tasks.nv
    Task(Task),
    /// Read the embedded Nieve language reference
    Docs(Docs),
    /// Start or query the language server
    Lsp(Lsp),
    /// Print generated JSON Schemas
    Schema(Schema),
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
            Commands::Ast(command) => command.run()?,
            Commands::Check(command) => return command.run(),
            Commands::Lint(command) => return command.run(),
            Commands::Fmt(command) => return command.run(),
            Commands::Run(command) => return command.run(),
            Commands::Test(command) => return command.run(),
            Commands::Spec(command) => return command.run(),
            Commands::Complete(command) => return command.run(),
            Commands::Task(command) => return command.run(),
            Commands::Docs(command) => command.run()?,
            Commands::Lsp(command) => command.run()?,
            Commands::Schema(command) => command.run()?,
            Commands::Completion(command) => command.run(),
        }
        Ok(ExitCode::SUCCESS)
    }
}
