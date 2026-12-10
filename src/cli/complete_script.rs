use std::{path::PathBuf, process::ExitCode};

use super::run;

/// Complete a script's projected CLI (`usage complete-word` semantics).
#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve complete echo.nv -- echo --l",
        help = "List candidates for a partial script command line"
    ),
    exit_code(0, "Candidates were printed"),
    exit_code(1, "The file has error diagnostics"),
    exit_code(2, "Invalid invocation or analysis could not be completed")
)]
pub(super) struct CompleteScript {
    /// Nieve source file whose entry signature is completed
    file: PathBuf,
    /// Words typed so far, starting with the program name
    words: Vec<String>,
    /// Name of the entry function
    #[usage(long, default = "main", value_name = "NAME")]
    entry: String,
    /// Index of the word being completed; defaults to the last word
    #[usage(long)]
    cword: Option<usize>,
}

impl CompleteScript {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        run::complete_script(&self.file, &self.entry, &self.words, self.cword)
    }
}
