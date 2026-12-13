//! Run a checked file's entry function with the minimal interpreter or the FuseVM backend.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;

use nieve_analysis::db::{
    self, CallableKey, FunctionId, FunctionSignature, Host, HostOp, RunError, RunLimits, RunValue,
};
use nieve_ir::HirFunction;
use salsa::Cancelled;

use crate::{PackageData, Snapshot, SourceFile};

impl Snapshot {
    /// Run the function named `entry` declared in `file` when `file` is analyzed within
    /// `package`. Host functions go to `host`. Check the file first: the runner does not run bodies
    /// with error diagnostics. `arguments` are the entry parameters in declaration order.
    ///
    /// Before the entry runs, operations the entry reaches are compared to
    /// [`Host::implemented_ops`]; missing ones become [`RunError::MissingOps`].
    pub fn run(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
        arguments: Vec<RunValue>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<Result<RunValue, RunError>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let required = db::required_ops(&self.db, package, file, entry)?;
            let missing = db::missing_ops(&required, host.implemented_ops());
            if !missing.is_empty() {
                return Err(RunError::MissingOps(
                    missing.into_iter().map(|op| op.name).collect(),
                ));
            }
            db::run_entry(&self.db, package, file, entry, arguments, host, limits)
        }))
    }

    /// Host operations declared in packages this analysis can see (bodyless host callables).
    pub fn declared_ops(&self, package: PackageData) -> Result<Vec<HostOp>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::declared_ops(&self.db, package).clone()
        }))
    }

    /// Host operations the entry named `entry` in `file` can reach.
    pub fn required_ops(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
    ) -> Result<Result<Vec<HostOp>, RunError>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::required_ops(&self.db, package, file, entry)
        }))
    }

    /// Like [`Self::run`], but lowers HIR → IR → FuseVM chunks and executes on the VM.
    pub fn run_vm(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
        arguments: Vec<RunValue>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<Result<RunValue, RunError>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let required = db::required_ops(&self.db, package, file, entry)?;
            let missing = db::missing_ops(&required, host.implemented_ops());
            if !missing.is_empty() {
                return Err(RunError::MissingOps(
                    missing.into_iter().map(|op| op.name).collect(),
                ));
            }
            run_entry_vm(&self.db, package, file, entry, arguments, host, limits)
        }))
    }

    /// The signature of `entry` in `file`, or `None` when the file declares no such function.
    pub fn entry_signature(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
    ) -> Result<Option<FunctionSignature>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            entry_function(&self.db, package, file, entry)
                .ok()
                .and_then(|function| db::function_signature(&self.db, function).clone())
        }))
    }

    /// Unit enum variants by type name, for projecting choice flags.
    pub fn enum_variants(
        &self,
        package: PackageData,
    ) -> Result<std::collections::HashMap<String, Vec<String>>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let mut enums = std::collections::HashMap::new();
            for &id in db::package_enums(&self.db, package) {
                let Some(data) = db::enum_data(&self.db, id).clone() else {
                    continue;
                };
                let variants = data
                    .variants
                    .iter()
                    .filter_map(|variant| variant.name.clone())
                    .collect();
                enums.insert(data.name, variants);
            }
            enums
        }))
    }

    /// Run `entry` with the legacy argv convention: no parameters, or one `List<String>`.
    pub fn run_argv(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
        argv: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<Result<RunValue, RunError>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let arguments = bind_argv(&self.db, package, file, entry, argv)?;
            let required = db::required_ops(&self.db, package, file, entry)?;
            let missing = db::missing_ops(&required, host.implemented_ops());
            if !missing.is_empty() {
                return Err(RunError::MissingOps(
                    missing.into_iter().map(|op| op.name).collect(),
                ));
            }
            db::run_entry(&self.db, package, file, entry, arguments, host, limits)
        }))
    }
    /// Run the embedding argv convention on FuseVM for differential tests.
    #[doc(hidden)]
    pub fn run_argv_vm(
        &self,
        package: PackageData,
        file: SourceFile,
        entry: &str,
        argv: Vec<String>,
        host: &mut dyn Host,
        limits: RunLimits,
    ) -> Result<Result<RunValue, RunError>, Cancelled> {
        let arguments = Cancelled::catch(AssertUnwindSafe(|| {
            bind_argv(&self.db, package, file, entry, argv)
        }))?;
        match arguments {
            Ok(arguments) => self.run_vm(package, file, entry, arguments, host, limits),
            Err(error) => Ok(Err(error)),
        }
    }
}

fn bind_argv(
    db: &dyn db::Db,
    package: PackageData,
    file: SourceFile,
    entry: &str,
    argv: Vec<String>,
) -> Result<Vec<RunValue>, RunError> {
    match entry_parameter_count(db, package, file, entry)? {
        0 => Ok(Vec::new()),
        1 => Ok(vec![RunValue::List(
            argv.into_iter().map(RunValue::String).collect(),
        )]),
        count => Err(RunError::InvalidEntry(format!(
            "`{entry}` takes {count} parameters; use typed run arguments"
        ))),
    }
}

fn run_entry_vm(
    db: &dyn db::Db,
    package: PackageData,
    file: SourceFile,
    entry: &str,
    arguments: Vec<RunValue>,
    host: &mut dyn Host,
    limits: RunLimits,
) -> Result<RunValue, RunError> {
    let function = entry_function(db, package, file, entry)?;
    let parameter_count = db::function_signature(db, function)
        .as_ref()
        .map_or(0, |signature| signature.parameters.len());
    if arguments.len() != parameter_count {
        return Err(RunError::InvalidEntry(format!(
            "`{entry}` takes {parameter_count} parameters; got {}",
            arguments.len()
        )));
    }

    let mut functions: Vec<HirFunction> = Vec::new();
    let mut host_keys: HashMap<String, CallableKey> = HashMap::new();
    let mut sources = HashMap::new();
    let mut pending = vec![function];
    let mut seen = HashSet::new();
    while let Some(candidate) = pending.pop() {
        if !seen.insert(candidate) {
            continue;
        }
        let linked = db::linked_function_hir(db, candidate);
        let Some(hir) = &linked.body else {
            return Err(RunError::Unsupported {
                function: Some(candidate.key(db).name.clone()),
            });
        };
        host_keys.extend(
            linked
                .host_functions
                .iter()
                .map(|(name, key)| (name.to_string(), key.clone())),
        );
        if let Some(source) = db::function_run_source(db, candidate) {
            sources.insert(hir.symbol.to_string(), source);
        }
        functions.push((**hir).clone());
        pending.extend(
            linked
                .functions
                .iter()
                .cloned()
                .map(|key| FunctionId::new(db, package, key)),
        );
    }

    let compiled = nieve_vm::compile_functions(&functions)?;
    nieve_vm::run_compiled(
        &compiled,
        db::function_chunk_symbol(db, function).as_str(),
        arguments,
        host,
        &host_keys,
        &sources,
        limits,
    )
}

fn entry_parameter_count(
    db: &dyn db::Db,
    package: PackageData,
    file: SourceFile,
    entry: &str,
) -> Result<usize, RunError> {
    let function = entry_function(db, package, file, entry)?;
    Ok(db::function_signature(db, function)
        .as_ref()
        .map_or(0, |signature| signature.parameters.len()))
}

fn entry_function<'db>(
    db: &'db dyn db::Db,
    package: PackageData,
    file: SourceFile,
    entry: &str,
) -> Result<FunctionId<'db>, RunError> {
    let inputs = &db::package_inputs(db, package).files;
    let module = inputs
        .iter()
        .position(|&input| input == file)
        .and_then(|index| db::package_modules(db, package).get(index))
        .ok_or_else(|| RunError::MissingEntry(entry.to_owned()))?;
    let module = module.path(db);
    let candidates: Vec<_> = db::package_functions(db, package)
        .iter()
        .copied()
        .filter(|function| {
            let key = function.key(db);
            key.module == *module && key.name == entry && key.kind == db::CallableKind::Function
        })
        .collect();
    match candidates.as_slice() {
        [] => Err(RunError::MissingEntry(entry.to_owned())),
        [function] => Ok(*function),
        _ => Err(RunError::InvalidEntry(format!(
            "`{entry}` is overloaded; the entry must be a single function"
        ))),
    }
}
