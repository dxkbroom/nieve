mod coverage;
mod list;
mod lookup;
mod search;
mod show;

use crate::report::documentation::{self as report, Format, Topic};

/// Read or search the embedded Nieve language reference
#[derive(usage_rs::Args)]
#[usage(
    example("nieve docs", help = "List available reference topics"),
    example("nieve docs show function", help = "Read how to declare a function"),
    example(
        "nieve docs show nv::syntax::parameter --format markdown",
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
    Search(search::Search),
    Show(show::Show),
}

struct TopicArg(&'static Topic);

impl usage_rs::spec::ValueEnum for TopicArg {
    const CHOICES: &'static [&'static str] = report::TOPIC_NAMES;

    fn from_choice(value: &str) -> Option<Self> {
        report::find(value).map(Self)
    }
}

impl Docs {
    pub(super) fn run(self) -> Result<(), String> {
        match self.command {
            Some(Commands::Coverage(command)) => command.run(self.format),
            Some(Commands::Lookup(command)) => command.run(self.format),
            Some(Commands::List(command)) => command.run(self.format),
            Some(Commands::Search(command)) => command.run(self.format, self.agent),
            Some(Commands::Show(command)) => command.run(self.format, self.agent),
            None => report::list(self.format),
        }
    }
}
