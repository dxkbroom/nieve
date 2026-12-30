use crate::report::documentation::{self, Format};

/// Audit dedicated standard library callable topics, examples and Related links
#[derive(usage_rs::Args)]
pub(super) struct Coverage;

impl Coverage {
    pub(super) fn run(self, format: Format) -> Result<(), String> {
        documentation::coverage(format)
    }
}
