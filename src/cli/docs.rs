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

#[derive(usage_rs::ValueEnum)]
enum Thing {
    /// Declare a function
    #[usage(name = "nv::syntax::function", visible_alias = "function")]
    Function,
    /// Write labeled and positional parameters
    #[usage(name = "nv::syntax::parameter", visible_alias = "parameter")]
    Parameter,
    /// Pass arguments to a function
    #[usage(name = "nv::syntax::call", visible_alias = "call")]
    Call,
}

impl Docs {
    pub(super) fn run(self) {
        match self.thing {
            Some(thing) => report::documentation::print(thing.topic()),
            None => report::documentation::list(documentation::TOPICS),
        }
    }
}

impl Thing {
    fn topic(self) -> &'static Topic {
        match self {
            Self::Function => &documentation::FUNCTION,
            Self::Parameter => &documentation::PARAMETER,
            Self::Call => &documentation::CALL,
        }
    }
}
