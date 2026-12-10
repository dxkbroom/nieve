use std::{path::PathBuf, process::ExitCode};

use super::run;

#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve spec echo.nv",
        help = "Print the usage KDL projected from `main`"
    ),
    exit_code(0, "The projected spec was printed"),
    exit_code(1, "The file has error diagnostics"),
    exit_code(2, "Invalid invocation or the entry has no projected spec")
)]
pub(super) struct Spec {
    /// Nieve source file whose entry signature is projected
    file: PathBuf,
    /// Name of the entry function
    #[usage(long, default = "main", value_name = "NAME")]
    entry: String,
}

impl Spec {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        run::print_projected_spec(&self.file, &self.entry)
    }
}
