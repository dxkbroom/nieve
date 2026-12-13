use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_analysis::{Package, is_source_directory, source_files_in_directory};
use nieve_fmt::{FormatError, FormatOptions, check_source, format_source};

#[derive(usage_rs::Args)]
#[usage(
    example("nieve fmt src/main.nv", help = "Format one file"),
    example("nieve fmt --check", help = "Exit 1 if any file would change"),
    exit_code(0, "All files formatted, or already formatted with --check"),
    exit_code(1, "At least one file would change with --check"),
    exit_code(2, "Invalid invocation, I/O error, or a file has syntax errors")
)]
pub(super) struct Fmt {
    /// Nieve source files, directories, or package roots. Defaults to the current directory
    #[usage(default = ".")]
    paths: Vec<PathBuf>,
    /// Exit 1 if any file is not already formatted
    #[usage(long)]
    check: bool,
}

impl Fmt {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let paths = if self.paths.is_empty() {
            vec![PathBuf::from(".")]
        } else {
            self.paths.clone()
        };
        let options = FormatOptions::default();
        let mut files = Vec::new();
        for path in &paths {
            collect_files(path, &mut files)?;
        }
        files.sort();
        files.dedup();

        let mut would_change = false;
        for path in &files {
            let text =
                fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
            if self.check {
                match check_source(&text, &options) {
                    Ok(true) => {}
                    Ok(false) => {
                        println!("{}", path.display());
                        would_change = true;
                    }
                    Err(FormatError::SyntaxError) => {
                        return Err(format!(
                            "{}: refusing to format a file with syntax errors",
                            path.display()
                        ));
                    }
                    Err(error) => return Err(format!("{}: {error}", path.display())),
                }
            } else {
                let formatted = format_source(&text, &options).map_err(|error| match error {
                    FormatError::SyntaxError => format!(
                        "{}: refusing to format a file with syntax errors",
                        path.display()
                    ),
                    other => format!("{}: {other}", path.display()),
                })?;
                if formatted != text {
                    fs::write(path, &formatted)
                        .map_err(|error| format!("{}: {error}", path.display()))?;
                }
            }
        }

        Ok(if self.check && would_change {
            ExitCode::from(1)
        } else {
            ExitCode::SUCCESS
        })
    }
}

fn collect_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        if path.extension().is_some_and(|ext| ext == "nv") {
            out.push(path.to_owned());
        }
        return Ok(());
    }
    if !path.is_dir() {
        return Err(format!("{}: not a file or directory", path.display()));
    }

    if let Some(package) =
        Package::at(path).map_err(|error| format!("{}: {error}", path.display()))?
    {
        out.extend(
            package
                .source_files()
                .map_err(|error| format!("{}: {error}", path.display()))?,
        );
        return Ok(());
    }

    if is_source_directory(path).unwrap_or(false) {
        out.extend(
            source_files_in_directory(path)
                .map_err(|error| format!("{}: {error}", path.display()))?,
        );
        return Ok(());
    }

    let entries = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_file() && child.extension().is_some_and(|ext| ext == "nv") {
            out.push(child);
            continue;
        }
        if !child.is_dir() {
            continue;
        }
        let name = child
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if matches!(name, "target" | ".git" | "site" | "node_modules") {
            continue;
        }
        let is_package = Package::at(&child)
            .map(|package| package.is_some())
            .unwrap_or(false);
        if is_package || is_source_directory(&child).unwrap_or(false) || directory_has_nv(&child) {
            collect_files(&child, out)?;
        }
    }
    Ok(())
}

fn directory_has_nv(path: &Path) -> bool {
    fs::read_dir(path)
        .ok()
        .map(|entries| {
            entries.flatten().any(|entry| {
                let child = entry.path();
                child.is_file() && child.extension().is_some_and(|ext| ext == "nv")
            })
        })
        .unwrap_or(false)
}
