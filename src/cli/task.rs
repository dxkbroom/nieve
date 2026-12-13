//! `nieve task` runs `#[cli::command]` functions from a package's `tasks.nv`.

use std::{path::PathBuf, process::ExitCode};

use crate::cli::run;

#[derive(usage_rs::Args)]
#[usage(
    example("nieve task build", help = "Run the `build` command from tasks.nv"),
    example("nieve task migrate -- 2", help = "Pass task arguments after `--`"),
    exit_code(0, "The task returned Unit or 0"),
    exit_code(1, "The task failed or returned a non-zero status"),
    exit_code(2, "Invalid invocation or argument error")
)]
pub(super) struct Task {
    /// Task command name (use nested paths as `db.migrate` or repeated `--path` later)
    name: String,
    /// Directory containing `tasks.nv` (defaults to the current directory)
    #[usage(long, value_name = "DIR")]
    dir: Option<PathBuf>,
    /// Arguments for the task after `--`
    arguments: Vec<String>,
}

impl Task {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let root = self.dir.unwrap_or_else(|| PathBuf::from("."));
        let file = root.join("tasks.nv");
        if !file.is_file() {
            return Err(format!("no tasks.nv in {}", root.display()));
        }
        let mut argv: Vec<String> = self
            .name
            .split('.')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        argv.extend(self.arguments);
        run::run_script(&file, "main", &argv, false, false)
    }
}
