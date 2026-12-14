//! Values, limits and errors at the host execution boundary.

use std::fmt;

use super::CallableKey;
use crate::eval::{self, Value};

/// A value crossing the boundary between a running program and its host.
#[derive(Clone, Debug, PartialEq)]
pub enum RunValue {
    Unit,
    Bool(bool),
    Int(i64),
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
        name: String,
        arguments: Vec<(Option<String>, RunValue)>,
    },
    /// A value the runner cannot represent for the host yet, in debug form.
    Other(String),
}

impl RunValue {
    fn write(&self, formatter: &mut fmt::Formatter<'_>, quoted: bool) -> fmt::Result {
        match self {
            Self::Unit => formatter.write_str("()"),
            Self::Bool(value) => write!(formatter, "{value}"),
            Self::Int(value) => write!(formatter, "{value}"),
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
            Self::Variant { name, arguments } => {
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
    /// Evaluation steps, charged per expression and per copied value.
    pub fuel: u32,
    /// Nesting depth of expressions and calls together.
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

/// Why a run did not finish with a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The file declares no callable with the entry name.
    MissingEntry(String),
    /// The entry has a signature the runner does not support.
    InvalidEntry(String),
    /// A callable uses a construct the VM cannot run yet.
    Unsupported { function: Option<String> },
    /// The program threw.
    Thrown(Option<String>),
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
            } => write!(
                formatter,
                "`{function}` uses a construct the VM cannot run yet"
            ),
            Self::Unsupported { function: None } => {
                formatter.write_str("the program uses a construct the VM cannot run yet")
            }
            Self::Thrown(Some(message)) => write!(formatter, "uncaught error: {message}"),
            Self::Thrown(None) => formatter.write_str("uncaught error"),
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

/// Render an already-evaluated operand through the language's debug formatter.
pub fn runtime_debug(value: &RunValue) -> String {
    from_run_value(value).map_or_else(
        || value.to_string(),
        |value| eval::format::debug_value(&value, false),
    )
}

/// Prepare equality diagnostics for values that have already been executed by the VM.
pub fn runtime_equality_failure(
    actual: &RunValue,
    expected: &RunValue,
    want_equal: bool,
) -> Option<(String, String, String)> {
    let (left, right) = (from_run_value(actual), from_run_value(expected));
    let (Some(left), Some(right)) = (left, right) else {
        return ((actual == expected) != want_equal).then(|| {
            let detail = if want_equal {
                format!("- {actual}\n+ {expected}")
            } else {
                format!("both sides:\n  {actual}")
            };
            (actual.to_string(), expected.to_string(), detail)
        });
    };
    if (left == right) == want_equal {
        return None;
    }
    let pretty = eval::format::wants_line_diff(&left, &right);
    let actual_debug = eval::format::debug_value(&left, pretty);
    let expected_debug = eval::format::debug_value(&right, pretty);
    let detail = if want_equal {
        eval::format::equality_diff(&left, &right)
    } else {
        format!("both sides:\n  {actual_debug}")
    };
    Some((actual_debug, expected_debug, detail))
}

pub(super) fn from_run_value(value: &RunValue) -> Option<Value> {
    Some(match value {
        RunValue::Unit => Value::Unit,
        RunValue::Bool(value) => Value::Boolean(*value),
        RunValue::Int(value) => Value::Integer {
            negative: *value < 0,
            magnitude: u128::from(value.unsigned_abs()),
        },
        RunValue::Float(value) => Value::Float(value.to_bits()),
        RunValue::String(text) => Value::String(text.clone()),
        RunValue::List(items) => {
            Value::List(items.iter().map(from_run_value).collect::<Option<_>>()?)
        }
        RunValue::Map(entries) => Value::Map(
            entries
                .iter()
                .map(|(key, value)| Some((from_run_value(key)?, from_run_value(value)?)))
                .collect::<Option<_>>()?,
        ),
        RunValue::Variant { name, arguments } => Value::Variant {
            name: nieve_base::Name::new(name),
            arguments: arguments
                .iter()
                .map(|(label, value)| {
                    Some((
                        label.as_ref().map(|label| nieve_base::Name::new(label)),
                        from_run_value(value)?,
                    ))
                })
                .collect::<Option<_>>()?,
        },
        RunValue::Record { name, fields } => Value::Record {
            // Host values carry the record name without a definition identity.
            owner: crate::semantic::ItemKey::new(
                0,
                crate::semantic::ItemKind::Struct,
                nieve_base::Name::new(name),
                0,
            ),
            fields: fields
                .iter()
                .map(|(field, value)| Some((nieve_base::Name::new(field), from_run_value(value)?)))
                .collect::<Option<_>>()?,
        },
        RunValue::Other(_) => return None,
    })
}
