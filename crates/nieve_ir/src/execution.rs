//! Values and callable identities exchanged between checked programs and VM clients.

use std::fmt;

/// What kind of callable a [`CallableKey`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CallableKind {
    Function,
    Literal,
    Loader,
    Searcher,
    Initializer,
    OperationFunction,
    /// An instance method declared in an inherent `impl`, with a `self` receiver.
    Method,
    /// An associated function declared in an inherent `impl`, without a receiver.
    AssociatedFunction,
    /// The builder synthesized for a struct, which named construction calls.
    Builder,
}

/// A callable's identity that does not depend on positions: its module, name, kind and its
/// place among callables of the same module, name and kind. Initializers and builders are
/// named after their struct. Adding or removing other callables leaves it unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallableKey {
    /// The module path, such as `app::main` or `nv::num`; a detached file uses its path.
    pub module: String,
    pub name: String,
    pub kind: CallableKind,
    pub overload: usize,
}

/// A value crossing the boundary between a running program and its host.
#[derive(Clone, Debug, PartialEq)]
pub enum RunValue {
    Unit,
    Bool(bool),
    Int(i64),
    UInt(u64),
    WideInteger {
        negative: bool,
        magnitude: u128,
    },
    Char(char),
    Bytes(Vec<u8>),
    Float(f64),
    String(String),
    List(Vec<RunValue>),
    Map(Vec<(RunValue, RunValue)>),
    /// A struct value, by its declared name.
    Record {
        name: String,
        fields: Vec<(String, RunValue)>,
    },
    /// An enum value, by its variant name.
    Variant {
        owner: Option<String>,
        name: String,
        arguments: Vec<(Option<String>, RunValue)>,
    },
    /// An opaque value owned by the compiler execution environment.
    CompilerHandle(u32),
    /// A value the runner cannot represent for the host yet, in debug form.
    Other(String),
}

impl RunValue {
    fn write(&self, formatter: &mut fmt::Formatter<'_>, quoted: bool) -> fmt::Result {
        match self {
            Self::Unit => formatter.write_str("()"),
            Self::Bool(value) => write!(formatter, "{value}"),
            Self::Int(value) => write!(formatter, "{value}"),
            Self::UInt(value) => write!(formatter, "{value}"),
            Self::WideInteger {
                negative,
                magnitude,
            } => write!(
                formatter,
                "{}{magnitude}",
                if *negative && *magnitude != 0 {
                    "-"
                } else {
                    ""
                }
            ),
            Self::Char(value) => write!(formatter, "{value:?}"),
            Self::Bytes(value) => write!(formatter, "{value:?}"),
            Self::Float(value) => write!(formatter, "{value:?}"),
            Self::String(value) if quoted => write!(formatter, "{value:?}"),
            Self::String(value) => formatter.write_str(value),
            Self::List(items) => {
                formatter.write_str("[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    item.write(formatter, true)?;
                }
                formatter.write_str("]")
            }
            Self::Map(entries) => {
                formatter.write_str("[")?;
                if entries.is_empty() {
                    formatter.write_str(":")?;
                }
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    key.write(formatter, true)?;
                    formatter.write_str(": ")?;
                    value.write(formatter, true)?;
                }
                formatter.write_str("]")
            }
            Self::Record { name, fields } => {
                write!(formatter, "{name}(")?;
                for (index, (field, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{field}: ")?;
                    value.write(formatter, true)?;
                }
                formatter.write_str(")")
            }
            Self::Variant {
                name, arguments, ..
            } => {
                write!(formatter, ".{name}")?;
                if arguments.is_empty() {
                    return Ok(());
                }
                formatter.write_str("(")?;
                for (index, (label, value)) in arguments.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(", ")?;
                    }
                    if let Some(label) = label {
                        write!(formatter, "{label}: ")?;
                    }
                    value.write(formatter, true)?;
                }
                formatter.write_str(")")
            }
            Self::CompilerHandle(_) => formatter.write_str("<compiler value>"),
            Self::Other(debug) => write!(formatter, "<{debug}>"),
        }
    }
}

/// Strings print without quotes at the top level and quoted inside collections.
impl fmt::Display for RunValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(formatter, false)
    }
}

/// What implements the bodyless functions of host packages during a run.
pub trait Host {
    /// Perform one host call. An error ends the run with [`RunError::Host`].
    fn call(
        &mut self,
        function: &CallableKey,
        arguments: Vec<RunValue>,
    ) -> Result<RunValue, String>;

    /// Stable `#[host::op]` names this host answers. Preflight compares
    /// [`super::required_ops`] against this list and fails missing ones before the entry runs.
    fn implemented_ops(&self) -> &[&str] {
        &[]
    }
}

/// The execution budget of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunLimits {
    /// Fuel charged at function entries and loop back edges.
    pub fuel: u32,
    /// Maximum number of frames on the runtime call stack.
    pub depth: u16,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            fuel: 100_000_000,
            depth: 16_384,
        }
    }
}

/// The instruction's owning callable and its item-relative byte span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionLocation {
    pub function: String,
    pub span: std::ops::Range<usize>,
}

/// A VM failure with its source location, when an instruction caused the failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionFailure {
    pub error: RunError,
    pub location: Option<ExecutionLocation>,
}

/// Why a run did not finish with a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The file declares no callable with the entry name.
    MissingEntry(String),
    /// The entry has a signature the runner does not support.
    InvalidEntry(String),
    /// A callable uses a construct the VM cannot run yet.
    Unsupported {
        function: Option<String>,
        reason: String,
    },
    /// The program threw.
    Thrown(Option<String>),
    /// A thrown error describing a span in a decoded literal.
    ThrownRange {
        message: String,
        start: usize,
        length: usize,
    },
    /// The host refused or failed a call.
    Host(String),
    /// The entry reaches host operations this host does not implement (exit 69).
    MissingOps(Vec<String>),
    /// The fuel or depth budget ran out.
    Limit(&'static str),
    /// Arithmetic failed: overflow or division by zero.
    Arithmetic(&'static str),
    /// An assertion failed (`assert`, `fail`, `expect_throws`, or soft `check`s at the end).
    Assertion(Box<AssertionReport>),
    /// Any other evaluation failure, in debug form.
    Failed(String),
}

/// Reporter-facing details of an assertion failure. Boxed inside [`RunError`] to keep that enum
/// small for clippy's `result_large_err`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssertionReport {
    pub message: Option<String>,
    /// Source text of the failed condition, when available.
    pub condition: Option<String>,
    /// `actual` operand: source text and `Debug` form.
    pub left: Option<(String, String)>,
    /// `expected` operand: source text and `Debug` form.
    pub right: Option<(String, String)>,
    /// Equality diff or call-operand `Debug` lines.
    pub detail: Option<String>,
    /// Byte span of the assertion call in the entry file.
    pub span: std::ops::Range<usize>,
}

impl fmt::Display for RunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingEntry(name) => {
                write!(formatter, "no entry function `{name}` in this file")
            }
            Self::InvalidEntry(message) => formatter.write_str(message),
            Self::Unsupported {
                function: Some(function),
                reason,
            } => write!(
                formatter,
                "`{function}` uses a construct the VM cannot run yet: {reason}"
            ),
            Self::Unsupported {
                function: None,
                reason,
            } => write!(
                formatter,
                "the program uses a construct the VM cannot run yet: {reason}"
            ),
            Self::Thrown(Some(message)) => write!(formatter, "uncaught error: {message}"),
            Self::Thrown(None) => formatter.write_str("uncaught error"),
            Self::ThrownRange { message, .. } => write!(formatter, "uncaught error: {message}"),
            Self::Host(message) => write!(formatter, "host call failed: {message}"),
            Self::MissingOps(names) => {
                write!(formatter, "missing host operation")?;
                if names.len() == 1 {
                    write!(formatter, " `{}`", names[0])
                } else {
                    write!(formatter, "s: {}", names.join(", "))
                }
            }
            Self::Limit(what) => write!(formatter, "the run exceeded its {what} limit"),
            Self::Arithmetic(what) => formatter.write_str(what),
            Self::Assertion(report) => {
                formatter.write_str("assertion failed")?;
                if let Some(message) = &report.message {
                    write!(formatter, ": {message}")?;
                } else if let Some(condition) = &report.condition {
                    write!(formatter, ": {condition}")?;
                }
                Ok(())
            }
            Self::Failed(message) => write!(formatter, "evaluation failed: {message}"),
        }
    }
}

impl std::error::Error for RunError {}
