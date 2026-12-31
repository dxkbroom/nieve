use crate::report::documentation::{self, Format};

/// List reference topics
#[derive(usage_rs::Args)]
#[usage(example("nieve docs list --format json", help = "Read the topic index as JSON"))]
pub(super) struct List;

impl List {
    pub(super) fn run(
        self,
        format: Format,
        local: Option<&[nieve_docgen::Page]>,
    ) -> Result<(), String> {
        documentation::list(format, local)
    }
}
