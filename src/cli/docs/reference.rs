use crate::report::documentation::{self, Format};
use usage_rs::complete::{Candidate, CompleteCtx};

/// Read a reference topic
#[derive(usage_rs::Args)]
#[usage(example("nieve docs ref try --agent", help = "Read the agent view of try"))]
pub(super) struct Ref {
    /// Topic ID or alias
    #[usage(complete = complete_topics)]
    topic: String,
}

// Completion must never evaluate a checkout's MDX.
fn complete_topics(_: &impl Sized, _: &CompleteCtx<'_>) -> Vec<Candidate<'static>> {
    documentation::TOPIC_NAMES
        .iter()
        .map(|&name| Candidate::new(name))
        .collect()
}

impl Ref {
    pub(super) fn run(
        self,
        format: Format,
        agent: bool,
        local: Option<&[nieve_docgen::Page]>,
    ) -> Result<(), String> {
        documentation::print(&self.topic, format, agent, local)
    }
}
