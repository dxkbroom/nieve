mod list;
mod search;

use nieve_analysis::documentation::{self, Topic};

use crate::report::documentation::{self as report, Format};

/// Read or search the embedded Nieve language reference
#[derive(usage_rs::Args)]
#[usage(
    example("nieve docs", help = "List available reference topics"),
    example("nieve docs function", help = "Read how to declare a function"),
    example(
        "nieve docs nv::syntax::parameter --format markdown",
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
    /// Topic ID or short alias. Omit it to list topics.
    #[usage(value_enum)]
    topic: Option<TopicArg>,
    /// Output format
    #[usage(long, global, default = "terminal", value_enum)]
    format: Format,
    #[usage(subcommand)]
    command: Option<Commands>,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    List(list::List),
    Search(search::Search),
}

struct TopicArg(&'static Topic);

impl usage_rs::spec::ValueEnum for TopicArg {
    const CHOICES: &'static [&'static str] = documentation::TOPIC_NAMES;

    fn from_choice(value: &str) -> Option<Self> {
        documentation::find(value).map(Self)
    }
}

impl Docs {
    pub(super) fn run(self) -> Result<(), String> {
        match (self.command, self.topic) {
            (Some(Commands::List(command)), None) => command.run(self.format),
            (Some(Commands::Search(command)), None) => command.run(self.format),
            (None, Some(topic)) => report::print(topic.0, self.format),
            (None, None) => report::list(self.format),
            (Some(_), Some(_)) => Err("specify either a topic or a docs subcommand".to_owned()),
        }
    }
}
