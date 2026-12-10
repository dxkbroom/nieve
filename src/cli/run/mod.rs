mod cli_spec;
mod complete_word;
pub(crate) mod shebang;
mod subcommands;

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use nieve_session::{
    CallableKey, Host, HostModuleSource, HostPackageSource, RunLimits, RunValue, Session,
};

use crate::report;

use self::cli_spec::{BindOutcome, EntryCli, bin_name, find_entry_function};
use self::shebang::ShebangVfs;

/// The host package `nieve run` provides. Scripts import its modules as `sys::io`, `sys::env` and
/// `sys::process`; this command implements their bodyless functions.
const SYS_MODULES: [(&str, &str); 3] = [
    ("env", include_str!("sys/env.nv")),
    ("io", include_str!("sys/io.nv")),
    ("process", include_str!("sys/process.nv")),
];

const CLI_MODULES: [(&str, &str); 1] = [("api", include_str!("cli/api.nv"))];

#[derive(usage_rs::Args)]
#[usage(
    example("nieve run hello.nv", help = "Run the `main` function of a script"),
    example(
        "nieve run greet.nv -- ada grace",
        help = "Pass arguments to a `main(args: List<String>)` entry"
    ),
    example(
        "nieve run echo.nv -- hi --loud",
        help = "Pass typed flags and positionals from `main`'s signature"
    ),
    exit_code(0, "The entry returned `Unit`, a non-integer value, or 0"),
    exit_code(
        1,
        "The file has error diagnostics, the run failed, or the entry returned 1"
    ),
    exit_code(
        2,
        "Invalid invocation, argument error, or analysis could not be completed"
    )
)]
pub(super) struct Run {
    /// Nieve source file to run. It can import the `sys::io`, `sys::env` and `sys::process` host
    /// modules
    file: PathBuf,
    /// Arguments for the entry function, after `--`
    arguments: Vec<String>,
    /// Name of the entry function
    #[usage(long, default = "main", value_name = "NAME")]
    entry: String,
}

impl Run {
    pub(super) fn run(self) -> Result<ExitCode, String> {
        let prepared = match prepare_script(&self.file) {
            Ok(prepared) => prepared,
            Err(PrepareError::Diagnostics) => return Ok(ExitCode::from(1)),
            Err(PrepareError::Message(message)) => return Err(message),
        };
        let cli = match entry_cli(&prepared, &self.entry) {
            Ok(cli) => cli,
            Err(message) if message.starts_with("no entry function") => {
                eprintln!("error: {message}");
                return Ok(ExitCode::from(1));
            }
            Err(message) => return Err(message),
        };
        let (values, entry) = match cli.bind_argv(&prepared.bin, &self.arguments) {
            BindOutcome::Values { values, entry } => {
                (values, entry.unwrap_or_else(|| self.entry.clone()))
            }
            BindOutcome::Help(help) => {
                print!("{help}");
                return Ok(ExitCode::SUCCESS);
            }
            BindOutcome::Error { message, synopsis } => {
                eprintln!("error: {message}");
                eprintln!("{synopsis}");
                return Ok(ExitCode::from(2));
            }
        };
        execute(&prepared, &entry, values, self.arguments)
    }
}

pub(crate) enum PrepareError {
    Diagnostics,
    Message(String),
}

/// Shared load + check for `nieve run` and `nieve spec`.
pub(crate) struct PreparedScript {
    pub(crate) bin: String,
    pub(crate) session: Session,
    pub(crate) package: nieve_session::PackageData,
    pub(crate) source: nieve_session::SourceFile,
}

pub(crate) fn prepare_script(path: &Path) -> Result<PreparedScript, PrepareError> {
    let mut session = Session::with_vfs(Box::new(ShebangVfs::std()));
    session
        .set_host_api(vec![sys_package(), cli_package()])
        .map_err(|error| PrepareError::Message(error.to_string()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let package = session
        .load_detached(parent, std::slice::from_ref(&path.to_path_buf()))
        .map_err(|error| PrepareError::Message(error.to_string()))?;
    let source = session
        .load_file(path)
        .map_err(|error| PrepareError::Message(error.to_string()))?;
    let snapshot = session.snapshot();
    let diagnostics = snapshot
        .diagnostics(package, source)
        .map_err(|_| PrepareError::Message("analysis was cancelled".to_owned()))?
        .unwrap_or_default();
    if diagnostics
        .iter()
        .any(|diagnostic| !diagnostic.is_warning())
    {
        report::print_text(
            path,
            snapshot.text(source).to_string(),
            snapshot.parse(source),
            &diagnostics,
        );
        return Err(PrepareError::Diagnostics);
    }
    Ok(PreparedScript {
        bin: bin_name(path),
        session,
        package,
        source,
    })
}

fn entry_cli(prepared: &PreparedScript, entry: &str) -> Result<EntryCli, String> {
    let snapshot = prepared.session.snapshot();
    let signature = snapshot
        .entry_signature(prepared.package, prepared.source, entry)
        .map_err(|_| "analysis was cancelled".to_owned())?
        .ok_or_else(|| format!("no entry function `{entry}` in this file"))?;
    let ast = snapshot
        .ast(prepared.source)
        .map_err(|_| "analysis was cancelled".to_owned())?;
    let function = find_entry_function(ast, entry)
        .ok_or_else(|| format!("no entry function `{entry}` in this file"))?;
    let text = snapshot.source_text(prepared.source);
    let enums = entry_enums(&snapshot, prepared.package)?;
    EntryCli::from_signature(&signature, function, ast, text, &prepared.bin, &enums)
}

fn entry_enums(
    snapshot: &nieve_session::Snapshot,
    package: nieve_session::PackageData,
) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    snapshot
        .enum_variants(package)
        .map_err(|_| "analysis was cancelled".to_owned())
}

pub(crate) fn complete_script(
    path: &Path,
    entry: &str,
    words: &[String],
    cword: Option<usize>,
) -> Result<ExitCode, String> {
    let prepared = match prepare_script(path) {
        Ok(prepared) => prepared,
        Err(PrepareError::Diagnostics) => return Ok(ExitCode::from(1)),
        Err(PrepareError::Message(message)) => return Err(message),
    };
    let cli = entry_cli(&prepared, entry)?;
    let EntryCli::Projected(projected) = &cli else {
        // Empty and List<String> entries still complete help and bare words via a projected
        // empty/variadic spec rebuilt for completion.
        let kdl = cli.to_kdl(&prepared.bin);
        let spec: usage::Spec = kdl
            .parse()
            .map_err(|error| format!("projected spec did not parse: {error}"))?;
        for candidate in complete_word::complete_word(&spec, words, cword) {
            println!("{candidate}");
        }
        return Ok(ExitCode::SUCCESS);
    };
    for candidate in complete_word::complete_word(&projected.spec, words, cword) {
        println!("{candidate}");
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn print_projected_spec(path: &Path, entry: &str) -> Result<ExitCode, String> {
    let prepared = match prepare_script(path) {
        Ok(prepared) => prepared,
        Err(PrepareError::Diagnostics) => return Ok(ExitCode::from(1)),
        Err(PrepareError::Message(message)) => return Err(message),
    };
    let cli = entry_cli(&prepared, entry)?;
    let kdl = cli.to_kdl(&prepared.bin);
    print!("{kdl}");
    if !kdl.ends_with('\n') {
        println!();
    }
    Ok(ExitCode::SUCCESS)
}

fn execute(
    prepared: &PreparedScript,
    entry: &str,
    values: Vec<RunValue>,
    argv: Vec<String>,
) -> Result<ExitCode, String> {
    let snapshot = prepared.session.snapshot();
    let package = prepared.package;
    let file = prepared.source;
    let entry = entry.to_owned();
    // Calls nest as Rust recursion in the tree evaluator, so give the run a deep stack.
    let outcome = std::thread::Builder::new()
        .name("nieve-run".into())
        .stack_size(512 * 1024 * 1024)
        .spawn(move || {
            let mut host = Process {
                arguments: argv.clone(),
                stdout: io::stdout(),
            };
            let outcome = snapshot.run(
                package,
                file,
                &entry,
                values,
                &mut host,
                RunLimits::default(),
            );
            let _ = host.stdout.flush();
            outcome
        })
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "the run panicked".to_owned())?
        .map_err(|_| "analysis was cancelled".to_owned())?;
    match outcome {
        Ok(RunValue::Unit) => Ok(ExitCode::SUCCESS),
        Ok(RunValue::Int(code)) => Ok(ExitCode::from(u8::try_from(code).unwrap_or(1))),
        Ok(value) => {
            println!("{value}");
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            eprintln!("error: {error}");
            Ok(ExitCode::from(1))
        }
    }
}

fn sys_package() -> HostPackageSource {
    host_package("sys", &SYS_MODULES)
}

fn cli_package() -> HostPackageSource {
    host_package("cli", &CLI_MODULES)
}

fn host_package(name: &str, modules: &[(&str, &str)]) -> HostPackageSource {
    HostPackageSource {
        name: name.to_owned(),
        modules: modules
            .iter()
            .map(|(path, text)| HostModuleSource {
                path: (*path).to_owned(),
                text: (*text).into(),
            })
            .collect(),
    }
}

/// Implements the `sys` host package for one process.
struct Process {
    arguments: Vec<String>,
    stdout: io::Stdout,
}

impl Host for Process {
    fn call(
        &mut self,
        function: &CallableKey,
        arguments: Vec<RunValue>,
    ) -> Result<RunValue, String> {
        let io_error = |error: io::Error| error.to_string();
        match (
            function.module.as_str(),
            function.name.as_str(),
            arguments.as_slice(),
        ) {
            ("sys::io", "print", [value]) => write!(self.stdout, "{value}").map_err(io_error)?,
            ("sys::io", "println", [value]) => {
                writeln!(self.stdout, "{value}").map_err(io_error)?
            }
            ("sys::io", "eprint", [value]) => {
                self.stdout.flush().map_err(io_error)?;
                eprint!("{value}");
            }
            ("sys::io", "eprintln", [value]) => {
                self.stdout.flush().map_err(io_error)?;
                eprintln!("{value}");
            }
            ("sys::env", "args", []) => {
                return Ok(RunValue::List(
                    self.arguments
                        .iter()
                        .cloned()
                        .map(RunValue::String)
                        .collect(),
                ));
            }
            ("sys::env", "var_or", [RunValue::String(name), RunValue::String(fallback)]) => {
                return Ok(RunValue::String(
                    std::env::var(name).unwrap_or_else(|_| fallback.clone()),
                ));
            }
            ("sys::process", "exit", [RunValue::Int(code)]) => {
                self.stdout.flush().map_err(io_error)?;
                std::process::exit(i32::try_from(*code).unwrap_or(1));
            }
            (module, name, _) => {
                return Err(format!(
                    "`{module}::{name}` is not implemented by `nieve run`"
                ));
            }
        }
        Ok(RunValue::Unit)
    }
}
