use crate::report::documentation::{self, Format};

/// Search topic titles, aliases, and page text
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve docs search positional parameters",
    help = "Find pages about positional parameters"
))]
pub(super) struct Search {
    /// Words to search for
    #[usage(required)]
    query: Vec<String>,
}

impl Search {
    pub(super) fn run(
        self,
        format: Format,
        agent: bool,
        local: Option<&[nieve_docgen::Page]>,
    ) -> Result<(), String> {
        documentation::search(format, &self.query, agent, local)
    }
}
