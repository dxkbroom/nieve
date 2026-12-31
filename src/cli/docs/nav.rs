use crate::report::documentation::{self, Format};
use nieve_docgen::{Navigation, Page};
use std::path::Path;

/// Browse the authored navigation trees of a copo
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve docs nav --copo copos/nv --format json",
    help = "Inspect local navigation"
))]
pub(super) struct Nav;

impl Nav {
    pub(super) fn run(self, format: Format, local: Option<(&Path, &[Page])>) -> Result<(), String> {
        let nav: Navigation = match local {
            Some((root, pages)) => nieve_docgen::navigation(root, pages)?,
            None => {
                serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/navigation.json")))
                    .map_err(|e| e.to_string())?
            }
        };
        documentation::navigation(&nav, format)
    }
}
