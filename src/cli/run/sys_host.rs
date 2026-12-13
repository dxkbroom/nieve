//! Runtime host for the `sys` package: env overlay, process.run, time and random.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Write},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nieve_session::{CallableKey, Host, RunValue};

/// Implements the `sys` host package for one `nieve run` execution.
pub(super) struct Process {
    pub(super) arguments: Vec<String>,
    pub(super) stdout: io::Stdout,
    /// Overlay: `Some(value)` sets, `None` unsets over the process environment.
    overlay: HashMap<String, Option<String>>,
    cwd: Option<std::path::PathBuf>,
    started: Instant,
    rng: XorShift64,
}

impl Process {
    pub(super) fn new(arguments: Vec<String>) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xC0FFEE)
            ^ std::process::id() as u64;
        Self {
            arguments,
            stdout: io::stdout(),
            overlay: HashMap::new(),
            cwd: None,
            started: Instant::now(),
            rng: XorShift64::new(seed),
        }
    }

    fn env_get(&self, name: &str) -> Option<String> {
        match self.overlay.get(name) {
            Some(Some(value)) => Some(value.clone()),
            Some(None) => None,
            None => std::env::var(name).ok(),
        }
    }

    fn env_vars(&self) -> Vec<(String, String)> {
        let mut vars: HashMap<String, String> = std::env::vars().collect();
        for (name, value) in &self.overlay {
            match value {
                Some(value) => {
                    vars.insert(name.clone(), value.clone());
                }
                None => {
                    vars.remove(name);
                }
            }
        }
        let mut entries: Vec<_> = vars.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    fn cwd_path(&self) -> Result<std::path::PathBuf, String> {
        self.cwd
            .clone()
            .map(Ok)
            .unwrap_or_else(|| std::env::current_dir().map_err(|error| error.to_string()))
    }
}

impl Host for Process {
    fn implemented_ops(&self) -> &[&str] {
        &[
            "io.print",
            "io.println",
            "io.eprint",
            "io.eprintln",
            "env.args",
            "env.get",
            "env.has",
            "env.set",
            "env.unset",
            "env.vars",
            "env.cwd",
            "env.var_or",
            "process.exit",
            "process.run",
            "time.now",
            "time.monotonic",
            "time.sleep",
            "random.seed",
            "random.int",
            "random.float",
            "random.bytes",
        ]
    }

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
            ("sys::env", "get", [RunValue::String(name)]) => {
                return Ok(match self.env_get(name) {
                    Some(value) => some_string(value),
                    None => none(),
                });
            }
            ("sys::env", "has", [RunValue::String(name)]) => {
                return Ok(RunValue::Bool(self.env_get(name).is_some()));
            }
            ("sys::env", "set", [RunValue::String(name), RunValue::String(value)]) => {
                self.overlay.insert(name.clone(), Some(value.clone()));
            }
            ("sys::env", "unset", [RunValue::String(name)]) => {
                self.overlay.insert(name.clone(), None);
            }
            ("sys::env", "vars", []) => {
                return Ok(RunValue::Map(
                    self.env_vars()
                        .into_iter()
                        .map(|(k, v)| (RunValue::String(k), RunValue::String(v)))
                        .collect(),
                ));
            }
            ("sys::env", "cwd", []) => {
                return Ok(RunValue::String(
                    self.cwd_path()?.to_string_lossy().into_owned(),
                ));
            }
            ("sys::env", "var_or", [RunValue::String(name), RunValue::String(fallback)]) => {
                return Ok(RunValue::String(
                    self.env_get(name).unwrap_or_else(|| fallback.clone()),
                ));
            }
            ("sys::process", "exit", [RunValue::Int(code)]) => {
                self.stdout.flush().map_err(io_error)?;
                std::process::exit(i32::try_from(*code).unwrap_or(1));
            }
            ("sys::process", "run", [RunValue::List(argv), stdin, stdout, stderr]) => {
                return run_child(self, argv, stdin, stdout, stderr);
            }
            ("sys::time", "now", []) => {
                let millis = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|error| error.to_string())?
                    .as_millis();
                return Ok(RunValue::Int(i64::try_from(millis).unwrap_or(i64::MAX)));
            }
            ("sys::time", "monotonic", []) => {
                return Ok(RunValue::Int(
                    i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX),
                ));
            }
            ("sys::time", "sleep", [RunValue::Int(millis)]) => {
                let millis = u64::try_from(*millis).map_err(|_| "sleep millis must be >= 0")?;
                std::thread::sleep(Duration::from_millis(millis));
            }
            ("sys::random", "seed", [RunValue::Int(value)]) => {
                self.rng = XorShift64::new(*value as u64);
            }
            ("sys::random", "int", [RunValue::Int(bound)]) => {
                if *bound <= 0 {
                    return Err("random.int bound must be positive".into());
                }
                let bound = *bound as u64;
                return Ok(RunValue::Int((self.rng.next_u64() % bound) as i64));
            }
            ("sys::random", "float", []) => {
                let bits = self.rng.next_u64() >> 11;
                return Ok(RunValue::Float((bits as f64) / ((1u64 << 53) as f64)));
            }
            ("sys::random", "bytes", [RunValue::Int(count)]) => {
                let count = usize::try_from(*count).map_err(|_| "random.bytes count invalid")?;
                let mut out = String::with_capacity(count);
                for _ in 0..count {
                    out.push(char::from(self.rng.next_u64() as u8));
                }
                return Ok(RunValue::String(out));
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

fn some_string(value: String) -> RunValue {
    RunValue::Variant {
        name: "Some".into(),
        arguments: vec![(None, RunValue::String(value))],
    }
}

fn none() -> RunValue {
    RunValue::Variant {
        name: "None".into(),
        arguments: Vec::new(),
    }
}

fn run_child(
    host: &Process,
    argv: &[RunValue],
    stdin: &RunValue,
    stdout: &RunValue,
    stderr: &RunValue,
) -> Result<RunValue, String> {
    let mut words = Vec::with_capacity(argv.len());
    for item in argv {
        let RunValue::String(word) = item else {
            return Err("process.run argv must be a list of strings".into());
        };
        words.push(word.clone());
    }
    let [program, args @ ..] = words.as_slice() else {
        return Err("process.run argv must be non-empty".into());
    };
    let stdin_mode = IoMode::parse(stdin, "stdin")?;
    let stdout_mode = IoMode::parse(stdout, "stdout")?;
    let stderr_mode = IoMode::parse(stderr, "stderr")?;
    if matches!(stdout_mode, IoMode::Bytes { .. }) || matches!(stderr_mode, IoMode::Bytes { .. }) {
        return Err("process.run stdout/stderr cannot use .Bytes".into());
    }

    let mut command = Command::new(program);
    command.args(args);
    command.current_dir(host.cwd_path()?);
    command.env_clear();
    for (name, value) in host.env_vars() {
        command.env(name, value);
    }

    let stdin_bytes = match &stdin_mode {
        IoMode::Bytes { data } => Some(data.clone()),
        _ => None,
    };
    command.stdin(stdin_mode.to_stdio(true)?);
    command.stdout(stdout_mode.to_stdio(false)?);
    command.stderr(stderr_mode.to_stdio(false)?);

    let mut child = command.spawn().map_err(|error| error.to_string())?;
    if let Some(data) = stdin_bytes
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(data.as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let code = output.status.code().map(i64::from);
    let success = output.status.success();
    Ok(RunValue::Record {
        name: "RunResult".into(),
        fields: vec![
            (
                "status".into(),
                RunValue::Record {
                    name: "Status".into(),
                    fields: vec![
                        ("success".into(), RunValue::Bool(success)),
                        (
                            "code".into(),
                            match code {
                                Some(code) => RunValue::Variant {
                                    name: "Some".into(),
                                    arguments: vec![(None, RunValue::Int(code))],
                                },
                                None => none(),
                            },
                        ),
                    ],
                },
            ),
            (
                "stdout".into(),
                RunValue::String(String::from_utf8_lossy(&output.stdout).into_owned()),
            ),
            (
                "stderr".into(),
                RunValue::String(String::from_utf8_lossy(&output.stderr).into_owned()),
            ),
        ],
    })
}

enum IoMode {
    Pipe,
    Inherit,
    Null,
    File { path: String },
    Bytes { data: String },
}

impl IoMode {
    fn parse(value: &RunValue, label: &str) -> Result<Self, String> {
        let RunValue::Variant { name, arguments } = value else {
            return Err(format!("process.run {label} must be an IoMode"));
        };
        match (name.as_str(), arguments.as_slice()) {
            ("Pipe", []) => Ok(Self::Pipe),
            ("Inherit", []) => Ok(Self::Inherit),
            ("Null", []) => Ok(Self::Null),
            ("File", [(_, RunValue::String(path))]) => Ok(Self::File { path: path.clone() }),
            ("Bytes", [(_, RunValue::String(data))]) => Ok(Self::Bytes { data: data.clone() }),
            _ => Err(format!("unsupported IoMode for {label}: .{name}")),
        }
    }

    fn to_stdio(&self, for_stdin: bool) -> Result<Stdio, String> {
        Ok(match self {
            Self::Pipe | Self::Bytes { .. } => Stdio::piped(),
            Self::Inherit => Stdio::inherit(),
            Self::Null => Stdio::null(),
            Self::File { path } => {
                let file = if for_stdin {
                    File::open(path)
                } else {
                    File::create(path)
                }
                .map_err(|error| format!("{path}: {error}"))?;
                Stdio::from(file)
            }
        })
    }
}

/// Tiny seedable PRNG for `sys::random` without an extra crate.
struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }
}
