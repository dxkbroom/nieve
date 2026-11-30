use nieve_frontend::documentation::{self, Topic};

use crate::report;

/// Read the embedded Nieve language reference
#[derive(usage_rs::Args)]
#[usage(
    example("nieve docs", help = "List available reference topics"),
    example("nieve docs function", help = "Read how to declare a function"),
    example(
        "nieve docs nv::syntax::parameter",
        help = "Look up a topic by its qualified name"
    )
)]
pub(super) struct Docs {
    /// Reference topic. Omit it to list topics.
    #[usage(value_enum)]
    thing: Option<Thing>,
}

struct Thing(&'static Topic);

impl usage_rs::spec::ValueEnum for Thing {
    const CHOICES: &'static [&'static str] = documentation::TOPIC_NAMES;

    fn from_choice(value: &str) -> Option<Self> {
        documentation::find(value).map(Self)
    }
}

impl Docs {
    pub(super) fn run(self) {
        match self.thing {
            Some(thing) => report::documentation::print(thing.0),
            None => report::documentation::list(documentation::TOPICS),
        }
    }
}
