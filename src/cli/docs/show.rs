use super::TopicArg;
use crate::report::documentation::{self, Format};

/// Show a reference topic
#[derive(usage_rs::Args)]
#[usage(example("nieve docs show try --agent", help = "Read the agent view of try"))]
pub(super) struct Show {
    /// Topic ID or alias
    #[usage(value_enum)]
    topic: TopicArg,
}
impl Show {
    pub(super) fn run(self, format: Format, agent: bool) -> Result<(), String> {
        documentation::print(self.topic.0, format, agent)
    }
}
