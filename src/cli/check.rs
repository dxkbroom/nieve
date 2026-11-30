use std::path::PathBuf;

#[derive(usage_rs::Args)]
#[usage(
    example(
        "nieve check main.nv --format json",
        help = "Inspect diagnostic codes and spans"
    ),
    output("text", default, help = "Human-readable diagnostics"),
    output(
        "json",
        media_type = "application/json",
        framing = "json",
        help = "One JSON array of diagnostics"
    ),
    exit_code(0, "No error diagnostics"),
    exit_code(1, "At least one error diagnostic"),
    exit_code(2, "Invalid invocation or analysis could not be completed")
)]
pub(super) struct Check {
    /// Nieve source file to check in isolation
    file: PathBuf,
    /// Diagnostic output format
    #[usage(long, select, default = "text", choices("text", "json"))]
    format: String,
}

impl Check {
    pub(super) fn run(self) {
        println!("check file={:?} format={}", self.file, self.format);
    }
}
