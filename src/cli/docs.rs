mod coverage;
mod list;
mod lookup;
mod nav;
mod reference;
mod search;

use crate::report::documentation::{self as report, Format};

/// Read or search the embedded or local copo reference
#[derive(usage_rs::Args)]
#[usage(
    example("nieve docs", help = "List available reference topics"),
    example("nieve docs ref function", help = "Read how to declare a function"),
    example(
        "nieve docs ref nv::syntax::parameter --format markdown",
        help = "Export the topic as Markdown"
    ),
    output("terminal", default, help = "Formatted text with color in a terminal"),
    output("markdown", media_type = "text/markdown", help = "Portable Markdown"),
    output(
        "json",
        media_type = "application/json",
        framing = "json",
        help = "Structured reference content or matches"
    ),
    select = "--format"
)]
pub(super) struct Docs {
    /// Compile the authored reference in this copo directory
    #[usage(long, global)]
    copo: Option<std::path::PathBuf>,
    /// Use the agent reference where available
    #[usage(long, global)]
    agent: bool,
    /// Output format
    #[usage(long, global, default = "terminal", value_enum)]
    format: Format,
    #[usage(subcommand)]
    command: Option<Commands>,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    Coverage(coverage::Coverage),
    List(list::List),
    Lookup(lookup::Lookup),
    Nav(nav::Nav),
    Search(search::Search),
    Ref(reference::Ref),
}

impl Docs {
    pub(super) fn run(self) -> Result<(), String> {
        if self.copo.is_some()
            && matches!(
                self.command,
                Some(Commands::Coverage(_) | Commands::Lookup(_))
            )
        {
            return Err("--copo applies only to ref, list, nav and search".into());
        }
        let pages = self
            .copo
            .as_deref()
            .map(nieve_docgen::reference)
            .transpose()?;
        let local = pages.as_deref();
        match self.command {
            Some(Commands::Coverage(command)) => command.run(self.format),
            Some(Commands::Lookup(command)) => command.run(self.format),
            Some(Commands::Nav(command)) => {
                command.run(self.format, self.copo.as_deref().zip(local))
            }
            Some(Commands::List(command)) => command.run(self.format, local),
            Some(Commands::Search(command)) => command.run(self.format, self.agent, local),
            Some(Commands::Ref(command)) => command.run(self.format, self.agent, local),
            None => report::list(self.format, local),
        }
    }
}
