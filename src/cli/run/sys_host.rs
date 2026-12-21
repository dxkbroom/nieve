//! Runtime host for the `sys` package: env overlay, process.run, time and random.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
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
            "fs.read",
            "fs.read_text",
            "fs.write",
            "fs.append",
            "fs.write_text",
            "fs.append_text",
            "fs.list",
            "fs.stat",
            "fs.mkdir",
            "fs.remove",
            "fs.rename",
            "fs.copy",
            "fs.temp_dir",
            "fs.walk",
            "fs.glob",
            "term.is_tty",
            "term.size",
            "term.read_stdin",
            "term.write_stdout",
            "term.write_stderr",
            "permissions.query",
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
            ("sys::fs", "read", [RunValue::String(path)]) => {
                return Ok(RunValue::String(read_latin1(resolve_path(self, path)?)?));
            }
            ("sys::fs", "read_text", [RunValue::String(path)]) => {
                return Ok(RunValue::String(
                    fs::read_to_string(resolve_path(self, path)?)
                        .map_err(|error| format!("{path}: {error}"))?,
                ));
            }
            ("sys::fs", "write", [RunValue::String(path), RunValue::String(contents)]) => {
                write_latin1(resolve_path(self, path)?, contents)?;
            }
            ("sys::fs", "append", [RunValue::String(path), RunValue::String(contents)]) => {
                append_latin1(resolve_path(self, path)?, contents)?;
            }
            ("sys::fs", "write_text", [RunValue::String(path), RunValue::String(contents)]) => {
                let path = resolve_path(self, path)?;
                fs::write(&path, contents.as_bytes())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
            ("sys::fs", "append_text", [RunValue::String(path), RunValue::String(contents)]) => {
                append_bytes(resolve_path(self, path)?, contents.as_bytes())?;
            }
            ("sys::fs", "list", [RunValue::String(path)]) => {
                return Ok(RunValue::List(list_dir(resolve_path(self, path)?)?));
            }
            ("sys::fs", "stat", [RunValue::String(path)]) => {
                return stat_path(resolve_path(self, path)?);
            }
            ("sys::fs", "mkdir", [RunValue::String(path)]) => {
                fs::create_dir_all(resolve_path(self, path)?)
                    .map_err(|error| format!("{path}: {error}"))?;
            }
            ("sys::fs", "remove", [RunValue::String(path)]) => {
                remove_path(resolve_path(self, path)?)?;
            }
            ("sys::fs", "rename", [RunValue::String(from), RunValue::String(to)]) => {
                fs::rename(resolve_path(self, from)?, resolve_path(self, to)?)
                    .map_err(|error| error.to_string())?;
            }
            ("sys::fs", "copy", [RunValue::String(from), RunValue::String(to)]) => {
                fs::copy(resolve_path(self, from)?, resolve_path(self, to)?)
                    .map_err(|error| error.to_string())?;
            }
            ("sys::fs", "temp_dir", []) => {
                return Ok(RunValue::String(
                    std::env::temp_dir().to_string_lossy().into_owned(),
                ));
            }
            ("sys::fs", "walk", [RunValue::String(root), RunValue::Bool(hidden)]) => {
                return Ok(RunValue::List(walk_dir(
                    resolve_path(self, root)?,
                    *hidden,
                )?));
            }
            ("sys::fs", "glob", [RunValue::String(pattern)]) => {
                return Ok(RunValue::List(
                    glob_paths(self, pattern)?
                        .into_iter()
                        .map(RunValue::String)
                        .collect(),
                ));
            }
            ("sys::term", "is_tty", []) => {
                return Ok(RunValue::Bool(io::stdout().is_terminal()));
            }
            ("sys::term", "size", []) => {
                return Ok(match terminal_size::terminal_size() {
                    Some((terminal_size::Width(columns), terminal_size::Height(rows))) => {
                        RunValue::Variant {
                            owner: None,
                            name: "Some".into(),
                            arguments: vec![(
                                None,
                                RunValue::Record {
                                    name: "TermSize".into(),
                                    fields: vec![
                                        ("columns".into(), RunValue::Int(i64::from(columns))),
                                        ("rows".into(), RunValue::Int(i64::from(rows))),
                                    ],
                                },
                            )],
                        }
                    }
                    None => none(),
                });
            }
            ("sys::term", "read_stdin", []) => {
                let mut buf = String::new();
                io::stdin()
                    .read_to_string(&mut buf)
                    .map_err(|error| error.to_string())?;
                return Ok(RunValue::String(buf));
            }
            ("sys::term", "write_stdout", [RunValue::String(text)]) => {
                write!(self.stdout, "{text}").map_err(io_error)?;
            }
            ("sys::term", "write_stderr", [RunValue::String(text)]) => {
                self.stdout.flush().map_err(io_error)?;
                eprint!("{text}");
            }
            ("sys::permissions", "query", [RunValue::String(_descriptor)]) => {
                return Ok(RunValue::Variant {
                    owner: None,
                    name: "Granted".into(),
                    arguments: Vec::new(),
                });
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
        owner: None,
        name: "Some".into(),
        arguments: vec![(None, RunValue::String(value))],
    }
}

fn none() -> RunValue {
    RunValue::Variant {
        owner: None,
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
                                    owner: None,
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
        let RunValue::Variant {
            name, arguments, ..
        } = value
        else {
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

fn resolve_path(host: &Process, path: &str) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(path);
    if candidate.is_absolute() {
        return Ok(candidate);
    }
    Ok(host.cwd_path()?.join(candidate))
}

fn read_latin1(path: PathBuf) -> Result<String, String> {
    let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(bytes.into_iter().map(char::from).collect())
}

fn write_latin1(path: PathBuf, contents: &str) -> Result<(), String> {
    let bytes = latin1_bytes(&path, contents)?;
    fs::write(&path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}

fn append_latin1(path: PathBuf, contents: &str) -> Result<(), String> {
    let bytes = latin1_bytes(&path, contents)?;
    append_bytes(path, &bytes)
}

/// Encodes a byte string (one character per byte, U+0000 to U+00FF). Anything wider is refused
/// instead of being truncated; UTF-8 text goes through write_text and append_text.
fn latin1_bytes(path: &Path, contents: &str) -> Result<Vec<u8>, String> {
    contents
        .chars()
        .map(|ch| {
            u8::try_from(u32::from(ch)).map_err(|_| {
                format!(
                    "{}: U+{:04X} is not a byte; fs.write and fs.append take a byte string \
                     (use write_text or append_text for UTF-8 text)",
                    path.display(),
                    u32::from(ch)
                )
            })
        })
        .collect()
}

fn append_bytes(path: PathBuf, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn file_kind(meta: &fs::Metadata) -> RunValue {
    let name = if meta.file_type().is_symlink() {
        "Symlink"
    } else if meta.is_dir() {
        "Directory"
    } else if meta.is_file() {
        "File"
    } else {
        "Other"
    };
    RunValue::Variant {
        owner: None,
        name: name.into(),
        arguments: Vec::new(),
    }
}

fn modified_ms(meta: &fs::Metadata) -> Option<i64> {
    meta.modified().ok().and_then(|time| {
        time.duration_since(UNIX_EPOCH)
            .ok()
            .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
    })
}

fn stat_path(path: PathBuf) -> Result<RunValue, String> {
    let meta =
        fs::symlink_metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(RunValue::Record {
        name: "Stat".into(),
        fields: vec![
            ("kind".into(), file_kind(&meta)),
            (
                "size".into(),
                RunValue::Int(i64::try_from(meta.len()).unwrap_or(i64::MAX)),
            ),
            (
                "modified_ms".into(),
                match modified_ms(&meta) {
                    Some(ms) => RunValue::Variant {
                        owner: None,
                        name: "Some".into(),
                        arguments: vec![(None, RunValue::Int(ms))],
                    },
                    None => none(),
                },
            ),
        ],
    })
}

fn dir_entry(path: PathBuf) -> Result<RunValue, String> {
    let meta =
        fs::symlink_metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(RunValue::Record {
        name: "DirEntry".into(),
        fields: vec![
            (
                "path".into(),
                RunValue::String(path.to_string_lossy().into_owned()),
            ),
            ("name".into(), RunValue::String(name)),
            ("kind".into(), file_kind(&meta)),
        ],
    })
}

fn list_dir(path: PathBuf) -> Result<Vec<RunValue>, String> {
    let mut entries = Vec::new();
    let read = fs::read_dir(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    for entry in read {
        let entry = entry.map_err(|error| error.to_string())?;
        entries.push(dir_entry(entry.path())?);
    }
    entries.sort_by_key(entry_name);
    Ok(entries)
}

fn entry_name(value: &RunValue) -> String {
    let RunValue::Record { fields, .. } = value else {
        return String::new();
    };
    fields
        .iter()
        .find(|(name, _)| name == "name")
        .and_then(|(_, value)| match value {
            RunValue::String(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn remove_path(path: PathBuf) -> Result<(), String> {
    let meta =
        fs::symlink_metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if meta.is_dir() {
        fs::remove_dir(&path).map_err(|error| format!("{}: {error}", path.display()))
    } else {
        fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))
    }
}

fn walk_dir(root: PathBuf, hidden: bool) -> Result<Vec<RunValue>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let read = fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in read {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !hidden && name.starts_with('.') {
                continue;
            }
            let meta = entry
                .metadata()
                .map_err(|error| format!("{}: {error}", path.display()))?;
            out.push(dir_entry(path.clone())?);
            if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    out.sort_by_key(entry_path);
    Ok(out)
}

fn entry_path(value: &RunValue) -> String {
    let RunValue::Record { fields, .. } = value else {
        return String::new();
    };
    fields
        .iter()
        .find(|(name, _)| name == "path")
        .and_then(|(_, value)| match value {
            RunValue::String(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn glob_paths(host: &Process, pattern: &str) -> Result<Vec<String>, String> {
    let cwd = host.cwd_path()?;
    let mut matches = Vec::new();
    collect_glob(&cwd, &cwd, pattern, &mut matches)?;
    matches.sort();
    Ok(matches)
}

fn collect_glob(
    cwd: &Path,
    dir: &Path,
    pattern: &str,
    out: &mut Vec<String>,
) -> Result<(), String> {
    let read = fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for entry in read {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let relative = path
            .strip_prefix(cwd)
            .unwrap_or(path.as_path())
            .to_string_lossy()
            .replace('\\', "/");
        if glob_match(pattern, &relative) {
            out.push(relative.clone());
        }
        if entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            collect_glob(cwd, &path, pattern, out)?;
        }
    }
    Ok(())
}

fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let path: Vec<char> = path.chars().collect();
    fn go(pattern: &[char], path: &[char]) -> bool {
        match (pattern.first(), path.first()) {
            (None, None) => true,
            (Some('*'), _) => (0..=path.len()).any(|split| go(&pattern[1..], &path[split..])),
            (Some('?'), Some(_)) => go(&pattern[1..], &path[1..]),
            (Some(expected), Some(actual)) if expected == actual => go(&pattern[1..], &path[1..]),
            _ => false,
        }
    }
    go(&pattern, &path)
}

#[cfg(test)]
mod tests {
    use super::latin1_bytes;
    use std::path::Path;

    #[test]
    fn byte_strings_refuse_characters_wider_than_a_byte() {
        let path = Path::new("out.bin");
        assert_eq!(
            latin1_bytes(path, "a\u{e9}\u{ff}"),
            Ok(vec![b'a', 0xe9, 0xff])
        );
        let error = latin1_bytes(path, "h\u{e9}llo \u{20ac}").unwrap_err();
        assert!(error.contains("U+20AC is not a byte"), "{error}");
    }
}
