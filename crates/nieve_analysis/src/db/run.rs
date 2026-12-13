//! Run a checked program with the tree evaluator: the minimal interpreter behind `nieve run`.
//!
//! This reuses the compile-time evaluator (`crate::eval`) as a runtime interpreter. Runtime bodies
//! are lowered on demand into the evaluator's instruction set, and calls to bodyless functions
//! declared in host packages go to a [`Host`]. Host calls are synchronous here: there is no
//! suspension, scheduler, Nieve IR or FuseVM yet. Constructs the evaluator cannot express (lambdas,
//! `while`, `return`, field assignment, `var` parameter write-back, default arguments of runtime
//! callables, ...) stop the run with [`RunError::Unsupported`].

use std::{cell::RefCell, collections::HashMap, fmt, sync::Arc};

use crate::eval::{self, Error, ErrorKind, Expression, Kind, Program, ProgramKey, Value};
use crate::semantic::BodyKey;

use super::{CallableKey, Db, FunctionId, PackageData, SourceFile};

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
    /// A callable uses a construct the interpreter cannot run yet.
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
                "`{function}` uses a construct the interpreter cannot run yet"
            ),
            Self::Unsupported { function: None } => {
                formatter.write_str("the program uses a construct the interpreter cannot run yet")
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

/// Run the callable named `entry` declared in `file`, analyzed within `package`. `arguments` are
/// the entry's parameters in declaration order. A single `List<String>` argument is the legacy
/// form for scripts that take the raw argv. The caller is expected to have checked the program: a
/// body with error diagnostics does not run.
pub fn run_entry(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    entry: &str,
    arguments: Vec<RunValue>,
    host: &mut dyn Host,
    limits: RunLimits,
) -> Result<RunValue, RunError> {
    let inputs = &super::package_inputs(db, package).files;
    let module = inputs
        .iter()
        .position(|&input| input == file)
        .and_then(|index| super::package_modules(db, package).get(index))
        .ok_or_else(|| RunError::MissingEntry(entry.to_owned()))?;
    let module = module.path(db);
    let candidates: Vec<_> = super::package_functions(db, package)
        .iter()
        .copied()
        .filter(|function| {
            let key = function.key(db);
            key.module == *module && key.name == entry && key.kind == super::CallableKind::Function
        })
        .collect();
    let function = match candidates.as_slice() {
        [] => return Err(RunError::MissingEntry(entry.to_owned())),
        [function] => *function,
        _ => {
            return Err(RunError::InvalidEntry(format!(
                "`{entry}` is overloaded; the entry must be a single function"
            )));
        }
    };
    let key = super::effects::callable_body_key(db, function)
        .ok_or_else(|| RunError::MissingEntry(entry.to_owned()))?;
    let parameter_count = super::bodies::body_callable(db, function)
        .as_ref()
        .map_or(0, |info| info.parameter_count());
    if arguments.len() != parameter_count {
        return Err(RunError::InvalidEntry(format!(
            "`{entry}` takes {parameter_count} parameters; got {}",
            arguments.len()
        )));
    }
    let call_arguments: Vec<_> = arguments
        .iter()
        .enumerate()
        .map(|(slot, argument)| {
            let value = from_run_value(argument).ok_or_else(|| {
                RunError::InvalidEntry(format!(
                    "argument {slot} of `{entry}` cannot be passed to the runner"
                ))
            })?;
            Ok((
                slot,
                Expression {
                    span: 0..0,
                    kind: Kind::Value(value),
                },
            ))
        })
        .collect::<Result<_, RunError>>()?;
    let call = Expression {
        span: 0..0,
        kind: Kind::Call {
            target: key,
            parameter_count,
            arguments: call_arguments,
        },
    };

    let programs: RefCell<HashMap<BodyKey, Arc<Program>>> = RefCell::default();
    let unsupported: RefCell<Option<String>> = RefCell::default();
    let host = RefCell::new(host);
    let program = |key: ProgramKey| -> Result<Arc<Program>, ErrorKind> {
        match key {
            ProgramKey::Callable(body) => {
                if let Some(program) = programs.borrow().get(&body) {
                    return Ok(program.clone());
                }
                let compiled = runtime_program(db, package, body);
                match compiled {
                    Ok(program) => {
                        programs.borrow_mut().insert(body, program.clone());
                        Ok(program)
                    }
                    Err(kind) => {
                        let mut failed = unsupported.borrow_mut();
                        if failed.is_none() {
                            *failed = super::effects::function_for_body(db, package, body)
                                .map(|function| function.key(db).name.clone());
                        }
                        Err(kind)
                    }
                }
            }
            ProgramKey::Literal(body) => {
                let function = super::effects::function_for_body(db, package, body)
                    .ok_or(ErrorKind::InvalidLiteral)?;
                super::evaluation::literal_program(db, function)
            }
            ProgramKey::Constant(item) => {
                super::evaluation::constant_program_for(db, package, item)
            }
            ProgramKey::Attribute(item) => {
                super::evaluation::attribute_program_for(db, package, item)
            }
        }
    };
    let call_host = |body: BodyKey, arguments: Vec<Value>| -> Result<Value, ErrorKind> {
        let function = super::effects::function_for_body(db, package, body)
            .ok_or(ErrorKind::InvalidCallable)?;
        let arguments = arguments.iter().map(to_run_value).collect();
        let result = host
            .borrow_mut()
            .call(function.key(db), arguments)
            .map_err(ErrorKind::Host)?;
        from_run_value(&result).ok_or_else(|| {
            ErrorKind::Host(format!(
                "`{}` returned a value the runner cannot pass to Nieve",
                function.key(db).name
            ))
        })
    };
    let result = eval::evaluate_with_host(
        &call,
        eval::Limits {
            fuel: limits.fuel,
            depth: limits.depth,
        },
        &program,
        &|name| super::evaluation::session_resource(db, name),
        &|request, ty, item, from| {
            super::reflection::inspect(db, package, request, ty, item, from, false)
        },
        &call_host,
    );
    let source = file.text(db);
    // Runtime bodies keep item-relative spans; map them into file coordinates for reporters.
    let base = super::bodies::body_item_start(db, function).unwrap_or(0);
    let to_file = |span: std::ops::Range<usize>| (base + span.start)..(base + span.end);
    let condition_text = |span: &std::ops::Range<usize>| -> Option<String> {
        source
            .get(to_file(span.clone()))
            .map(|text| text.trim().to_owned())
    };
    let operand = |span: std::ops::Range<usize>, debug: String| -> Option<(String, String)> {
        Some((condition_text(&span)?, debug))
    };
    let to_assertion = |message: Option<String>,
                        condition: Option<std::ops::Range<usize>>,
                        left: Option<(std::ops::Range<usize>, String)>,
                        right: Option<(std::ops::Range<usize>, String)>,
                        detail: Option<String>,
                        span: std::ops::Range<usize>| {
        RunError::Assertion(Box::new(AssertionReport {
            message,
            condition: condition.as_ref().and_then(condition_text),
            left: left.and_then(|(span, debug)| operand(span, debug)),
            right: right.and_then(|(span, debug)| operand(span, debug)),
            detail,
            span: to_file(span),
        }))
    };
    match result {
        Ok((value, soft)) if soft.is_empty() => Ok(to_run_value(&value)),
        Ok((_, soft)) => {
            let failure = soft
                .into_iter()
                .next()
                .expect("soft failure list is non-empty");
            Err(to_assertion(
                failure.failure.message,
                failure.failure.condition,
                failure.failure.left,
                failure.failure.right,
                failure.failure.detail,
                failure.span,
            ))
        }
        Err(Error { kind, span }) => Err(match kind {
            ErrorKind::Unsupported | ErrorKind::InvalidCallable => RunError::Unsupported {
                function: unsupported.into_inner(),
            },
            ErrorKind::Thrown { message, .. } => RunError::Thrown(message),
            ErrorKind::Host(message) => RunError::Host(message),
            ErrorKind::FuelLimit => RunError::Limit("fuel"),
            ErrorKind::DepthLimit => RunError::Limit("depth"),
            ErrorKind::ValueLimit => RunError::Limit("value size"),
            ErrorKind::Overflow => RunError::Arithmetic("integer overflow"),
            ErrorKind::DivideByZero => RunError::Arithmetic("division by zero"),
            ErrorKind::Assertion(failure) => to_assertion(
                failure.message,
                failure.condition,
                failure.left,
                failure.right,
                failure.detail,
                span,
            ),
            other => RunError::Failed(format!("{other:?}")),
        }),
    }
}

/// Compile one callable for the runner: a host function forwards to the host, any other
/// callable lowers its checked body.
fn runtime_program(
    db: &dyn Db,
    package: PackageData,
    key: BodyKey,
) -> Result<Arc<Program>, ErrorKind> {
    let function: FunctionId<'_> =
        super::effects::function_for_body(db, package, key).ok_or(ErrorKind::InvalidCallable)?;
    let scoped = super::package_scope(db, package);
    let index = function.position(db).ok_or(ErrorKind::InvalidCallable)?;
    if scoped.scope.is_host_callable(index) {
        let info = scoped
            .scope
            .callable(index)
            .ok_or(ErrorKind::InvalidCallable)?;
        return Ok(crate::semantic::host_forwarding_program(key, info));
    }
    let info = super::bodies::body_callable(db, function)
        .as_ref()
        .ok_or(ErrorKind::InvalidCallable)?;
    let (_, file) = super::bodies::body_owner(db, function).ok_or(ErrorKind::InvalidCallable)?;
    let block = super::bodies::function_body(db, function)
        .as_ref()
        .ok_or(ErrorKind::InvalidCallable)?;
    let model = super::bodies::infer_body(db, function)
        .0
        .as_ref()
        .ok_or(ErrorKind::InvalidCallable)?;
    let resolver = super::bodies::body_resolver(db, function, key, file);
    crate::semantic::compile_runtime_body(block, model, info, &resolver).map_err(|error| error.kind)
}

fn to_run_value(value: &Value) -> RunValue {
    match value {
        Value::Integer {
            negative,
            magnitude,
        } => i128::try_from(*magnitude)
            .ok()
            .map(|magnitude| if *negative { -magnitude } else { magnitude })
            .and_then(|value| i64::try_from(value).ok())
            .map_or_else(|| RunValue::Other(format!("{value:?}")), RunValue::Int),
        Value::Float(bits) => RunValue::Float(f64::from_bits(*bits)),
        Value::String(text) | Value::TextLiteral(text) => RunValue::String(text.clone()),
        Value::Boolean(value) => RunValue::Bool(*value),
        Value::Unit => RunValue::Unit,
        Value::List(items) => RunValue::List(items.iter().map(to_run_value).collect()),
        Value::Map(entries) => RunValue::Map(
            entries
                .iter()
                .map(|(key, value)| (to_run_value(key), to_run_value(value)))
                .collect(),
        ),
        Value::Record { owner, fields } => RunValue::Record {
            name: owner.name.to_string(),
            fields: fields
                .iter()
                .map(|(name, value)| (name.to_string(), to_run_value(value)))
                .collect(),
        },
        Value::Variant { name, arguments }
        | Value::TypedVariant {
            name, arguments, ..
        } => RunValue::Variant {
            name: name.to_string(),
            arguments: arguments
                .iter()
                .map(|(label, value)| (label.map(|label| label.to_string()), to_run_value(value)))
                .collect(),
        },
        other => RunValue::Other(format!("{other:?}")),
    }
}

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

fn from_run_value(value: &RunValue) -> Option<Value> {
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
            // Synthetic owner: field access and wildcard matches key by name, not file identity.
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
