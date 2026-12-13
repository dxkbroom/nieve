//! Check Nieve scripts against the API a host application provides.
//!
//! An [`Engine`] is what one embedding VM holds for analysis. The host registers
//! [`HostPackage`]s: `.nv` modules under a name it chooses, whose bodyless functions the host
//! implements. Then it loads scripts, checks them and asks which host functions each one can
//! reach. Analysis is incremental: reloading one script or replacing one host package re-checks
//! only what depends on it. [`Engine::call`] runs a function of a checked script with the
//! minimal tree interpreter; the host answers its host calls through [`Host`]. Host calls are
//! synchronous for now: no suspension yet.
//!
//! ```
//! use indoc::indoc;
//! use nieve_embed::{Engine, HostPackage};
//!
//! let world = indoc! {r#"
//!     pub function spawn(_ name: String) -> Int;
//!
//!     pub function despawn(_ id: Int) -> Int;
//! "#};
//! let mut engine = Engine::new();
//! engine.register_host(HostPackage::new("engine").module("world", world))?;
//!
//! engine.load(
//!     "joined.nv",
//!     indoc! {r#"
//!         #![scope::import(engine::world, members: [spawn])]
//!
//!         function joined() -> Int {
//!             spawn("ada")
//!         }
//!     "#},
//! );
//! assert!(engine.check("joined.nv")?.is_empty());
//! let calls = engine.host_calls("joined.nv")?;
//! assert_eq!(calls[0].to_string(), "engine::world::spawn");
//!
//! engine.load(
//!     "broken.nv",
//!     indoc! {r#"
//!         function main() -> Int {
//!             missing()
//!         }
//!     "#},
//! );
//! let errors = engine.check("broken.nv")?;
//! assert_eq!(
//!     errors[0].to_string(),
//!     "broken.nv:2:5: error[nv::semantic::unknown_function]: unknown function `missing`",
//! );
//! # Ok::<(), nieve_embed::Error>(())
//! ```

use std::{collections::BTreeMap, fmt, ops::Range, sync::Arc};

pub use nieve_session::{CallableKey, Host, RunError, RunLimits, RunValue};

use nieve_session::{
    HostModuleSource, HostPackageSource, PackageData, PackageKind, Session, Snapshot, SourceFile,
    VfsPath,
};

/// A package the host provides: the name scripts import it by and its modules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPackage {
    source: HostPackageSource,
}

impl HostPackage {
    /// An empty package that scripts import as `name::module`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            source: HostPackageSource {
                name: name.into(),
                modules: Vec::new(),
            },
        }
    }

    /// Add module `path` (such as `world` or `world::entities`) with source `text`.
    pub fn module(mut self, path: impl Into<String>, text: impl Into<Arc<str>>) -> Self {
        self.source.modules.push(HostModuleSource {
            path: path.into(),
            text: text.into(),
        });
        self
    }

    /// The name scripts import the package by.
    pub fn name(&self) -> &str {
        &self.source.name
    }
}

/// Analysis state for one VM: the host API and the loaded scripts.
///
/// A script reaches only what it imports. Host packages are imported like any other package;
/// the host provides them instead of a manifest declaring them. The bundled `nv` package is
/// always in scope, and nothing else is: one script never sees the declarations of another. With
/// `engine::world` registered, this script can call `spawn` and nothing from any other script:
///
/// ```nieve
/// #![scope::import(engine::world, members: [spawn])]
///
/// function joined() -> Int {
///     spawn("ada")
/// }
/// ```
pub struct Engine {
    session: Session,
    hosts: BTreeMap<String, HostPackage>,
    scripts: BTreeMap<String, Script>,
}

#[derive(Clone, Copy)]
struct Script {
    file: SourceFile,
    unit: PackageData,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    /// An engine with no host packages and no scripts.
    pub fn new() -> Self {
        Self {
            session: Session::new(),
            hosts: BTreeMap::new(),
            scripts: BTreeMap::new(),
        }
    }

    /// Add `package`, replacing a registered package of the same name. On error the host API
    /// stays as it was.
    pub fn register_host(&mut self, package: HostPackage) -> Result<(), Error> {
        let mut hosts = self.hosts.clone();
        hosts.insert(package.name().to_owned(), package);
        self.set_hosts(hosts)
    }

    /// Remove the host package named `name`. Returns whether it was registered.
    pub fn unregister_host(&mut self, name: &str) -> bool {
        let mut hosts = self.hosts.clone();
        if hosts.remove(name).is_none() {
            return false;
        }
        self.set_hosts(hosts)
            .expect("removing a package keeps a valid host API");
        true
    }

    fn set_hosts(&mut self, hosts: BTreeMap<String, HostPackage>) -> Result<(), Error> {
        self.session
            .set_host_api(
                hosts
                    .values()
                    .map(|package| package.source.clone())
                    .collect(),
            )
            .map_err(|error| Error::InvalidHost(error.to_string()))?;
        self.hosts = hosts;
        Ok(())
    }

    /// Load script `name` with `source`, replacing a script of the same name. The name is how
    /// diagnostics refer to the script.
    pub fn load(&mut self, name: &str, source: impl Into<Arc<str>>) {
        let path = VfsPath::in_memory(format!("<script>/{name}"));
        let file = self.session.set_file_text(path, source.into());
        let unit = self.session.set_package(
            VfsPath::in_memory(format!("<script {name}>")),
            PackageKind::Detached,
            None,
            vec![file],
        );
        self.scripts.insert(name.to_owned(), Script { file, unit });
    }

    /// Remove script `name`. Returns whether it was loaded.
    pub fn unload(&mut self, name: &str) -> bool {
        if self.scripts.remove(name).is_none() {
            return false;
        }
        self.session
            .remove_package(&VfsPath::in_memory(format!("<script {name}>")));
        true
    }

    /// The names of the loaded scripts, sorted.
    pub fn scripts(&self) -> impl Iterator<Item = &str> {
        self.scripts.keys().map(String::as_str)
    }

    /// The errors and warnings of script `name`, in source order. Empty when it is clean.
    pub fn check(&self, name: &str) -> Result<Vec<Diagnostic>, Error> {
        let script = self.script(name)?;
        let snapshot = self.session.snapshot();
        let text = snapshot.text(script.file);
        let diagnostics = snapshot
            .diagnostics(script.unit, script.file)
            .unwrap_or_else(|_| unreachable!("the engine is the only writer"))
            .unwrap_or_default();
        Ok(diagnostics
            .into_iter()
            .map(|diagnostic| Diagnostic {
                script: name.to_owned(),
                code: diagnostic.code,
                severity: if diagnostic.is_warning() {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                start: Position::at(&text, diagnostic.span.start),
                end: Position::at(&text, diagnostic.span.end),
                span: diagnostic.span,
                message: diagnostic.message,
            })
            .collect())
    }

    /// The host functions that script `name` can reach, sorted. Reaching means naming: a host
    /// function counts whether the script calls it or uses it as a value (binds it to a local,
    /// passes it, returns it or stores it), directly or through the script's own functions, and
    /// even in code that cannot run. An overloaded function appears once, since a host grants
    /// functions by name. A host can refuse a script that reaches a function it does not grant.
    pub fn host_calls(&self, name: &str) -> Result<Vec<HostCall>, Error> {
        let script = self.script(name)?;
        let snapshot: Snapshot = self.session.snapshot();
        let calls = snapshot
            .host_calls(script.unit, script.file)
            .unwrap_or_else(|_| unreachable!("the engine is the only writer"));
        let mut calls: Vec<_> = calls
            .into_iter()
            .filter_map(|call| {
                let (package, module) = call.module.split_once("::")?;
                Some(HostCall {
                    package: package.to_owned(),
                    module: module.to_owned(),
                    function: call.name,
                })
            })
            .collect();
        calls.sort_unstable();
        calls.dedup();
        Ok(calls)
    }

    /// Run function `entry` of script `name` and return its value. `entry` takes no parameters
    /// or one `List<String>`, which receives `arguments`. Calls to the bodyless functions of host
    /// packages go to `host`, synchronously. A script with error diagnostics does not run.
    ///
    /// The engine stays loaded between calls: an embedder calls into the same scripts as often as
    /// it likes, and lowered bodies are recomputed only after a script or host package changes.
    /// The tree interpreter nests calls as Rust recursion, so deep recursion in a script needs a
    /// thread with a large stack.
    pub fn call(
        &self,
        name: &str,
        entry: &str,
        arguments: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<RunValue, Error> {
        self.call_impl(name, entry, arguments, host, limits, false)
    }

    /// Run a script on FuseVM during differential validation.
    #[doc(hidden)]
    pub fn call_vm(
        &self,
        name: &str,
        entry: &str,
        arguments: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<RunValue, Error> {
        self.call_impl(name, entry, arguments, host, limits, true)
    }

    fn call_impl(
        &self,
        name: &str,
        entry: &str,
        arguments: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
        vm: bool,
    ) -> Result<RunValue, Error> {
        let script = self.script(name)?;
        let errors = self.check(name)?.iter().filter(|d| d.is_error()).count();
        if errors > 0 {
            return Err(Error::Invalid {
                script: name.to_owned(),
                errors,
            });
        }
        let snapshot = self.session.snapshot();
        let outcome = if vm {
            snapshot.run_argv_vm(script.unit, script.file, entry, arguments, host, limits)
        } else {
            snapshot.run_argv(script.unit, script.file, entry, arguments, host, limits)
        };
        outcome
            .unwrap_or_else(|_| unreachable!("the engine is the only writer"))
            .map_err(Error::Run)
    }

    /// The concrete syntax tree of script `name`, as `nieve tree` prints it.
    pub fn syntax_tree(&self, name: &str) -> Result<String, Error> {
        let script = self.script(name)?;
        let snapshot = self.session.snapshot();
        Ok(snapshot
            .parse(script.file)
            .pretty_tree(&snapshot.text(script.file)))
    }

    fn script(&self, name: &str) -> Result<Script, Error> {
        self.scripts
            .get(name)
            .copied()
            .ok_or_else(|| Error::UnknownScript(name.to_owned()))
    }
}

/// A host function a script can reach.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostCall {
    /// The host package, such as `engine`.
    pub package: String,
    /// The module path within the package, such as `world`.
    pub module: String,
    pub function: String,
}

impl fmt::Display for HostCall {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}::{}::{}",
            self.package, self.module, self.function
        )
    }
}

/// Whether a diagnostic makes a script invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
}

/// A line and column, both starting at 1. Columns count characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

impl Position {
    fn at(text: &str, offset: usize) -> Self {
        let before = &text[..offset.min(text.len())];
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        Self {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }
}

/// A problem in a script, with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// The script's name, as given to [`Engine::load`].
    pub script: String,
    /// A stable code, such as `nv::semantic::unknown_function`.
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    /// The byte range in the script's source.
    pub span: Range<usize>,
    pub start: Position,
    pub end: Position,
}

impl Diagnostic {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(
            formatter,
            "{}:{}:{}: {severity}[{}]: {}",
            self.script, self.start.line, self.start.column, self.code, self.message
        )
    }
}

/// Why an engine call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No script with this name is loaded.
    UnknownScript(String),
    /// The host API was refused, for example a package named `nv` or a module path that is not
    /// identifiers separated by `::`.
    InvalidHost(String),
    /// The script has error diagnostics, so it cannot run.
    Invalid { script: String, errors: usize },
    /// The run stopped without a value.
    Run(RunError),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownScript(name) => write!(formatter, "no script named `{name}` is loaded"),
            Self::InvalidHost(message) => formatter.write_str(message),
            Self::Invalid { script, errors } => {
                write!(formatter, "`{script}` has {errors} error(s) and cannot run")
            }
            Self::Run(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for Error {}
