//! The host functions a callable or module can reach, as queries that iterate to a fixpoint over
//! cycles.
//!
//! Reaching means naming, not only calling: a function bound to a local, passed as an argument,
//! returned or stored can be called later, so a capability check that only followed direct
//! calls would under-report.
//!
//! Declared operations carry a stable [`HostOp`] identity from `#[host::op(name:, since:)]`.

use std::collections::BTreeSet;

use crate::ast::{Annotation, AnnotationContent, Argument, Expr, Function};

use super::{CallableKey, Db, FunctionId, ModuleId, bodies::infer_body, package_scope};

/// A host-package operation's stable identity.
///
/// `name` comes from `#[host::op(name: "...", since: N)]`, or defaults to
/// `<module-without-package>.<function>` when the attribute is absent.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostOp {
    /// Wire name pinned by `#[host::op]`, such as `io.print`.
    pub name: String,
    /// Protocol version from `since:`.
    pub since: i64,
    /// The callable that declares the operation.
    pub callable: CallableKey,
}

/// The host functions that calling `function` can reach: `function` itself if the host
/// implements it, otherwise every host function its body or parameter defaults name (called or
/// used as a value, reachable or not), directly or through other callables they name. An
/// overloaded name used as a value counts every overload. Mutually recursive callables form a
/// query cycle that salsa iterates from empty sets until they stop growing.
#[salsa::tracked(
    returns(ref),
    cycle_fn = recover,
    cycle_initial = initial
)]
pub fn function_host_calls<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    let package = function.package(db);
    let scoped = package_scope(db, package);
    let Some(index) = function.position(db) else {
        return BTreeSet::new();
    };
    let scope = &scoped.scope;
    if scope.is_host_callable(index) {
        return BTreeSet::from([function.key(db).clone()]);
    }
    let Some(file) = scope.callable_file(index) else {
        return BTreeSet::new();
    };
    let mut models = vec![&scoped.models[file]];
    if let Some(body) = &infer_body(db, function).0 {
        models.push(body);
    }
    let mut calls = BTreeSet::new();
    for used in scope.uses(scope.body_key(index), &models) {
        let Some(callee) = super::effects::function_for_body(db, package, used) else {
            continue;
        };
        calls.extend(function_host_calls(db, callee).iter().cloned());
    }
    calls
}

fn initial<'db>(
    _db: &'db dyn Db,
    _id: salsa::Id,
    _last: Option<&BTreeSet<CallableKey>>,
    _function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    BTreeSet::new()
}

fn recover<'db>(
    _db: &'db dyn Db,
    _cycle: &salsa::Cycle,
    _last: &BTreeSet<CallableKey>,
    value: BTreeSet<CallableKey>,
    _function: FunctionId<'db>,
) -> BTreeSet<CallableKey> {
    value
}

/// The host functions that the callables declared in `module` can reach, sorted by key. A
/// host can check this list before it runs a script, for example to refuse one that reaches
/// a function it does not grant. Constants cannot name functions, so file-level code reaches
/// nothing of its own.
#[salsa::tracked(returns(ref))]
pub fn module_host_calls<'db>(db: &'db dyn Db, module: ModuleId<'db>) -> Vec<CallableKey> {
    let package = module.package(db);
    let mut calls = BTreeSet::new();

    for &function in super::package_functions(db, package) {
        if function.key(db).module == *module.path(db) {
            calls.extend(function_host_calls(db, function).iter().cloned());
        }
    }
    calls.into_iter().collect()
}

/// Every bodyless host-package operation visible to `package`, with stable [`HostOp`] identity.
#[salsa::tracked(returns(ref))]
pub fn declared_ops(db: &dyn Db, package: super::PackageData) -> Vec<HostOp> {
    let scoped = package_scope(db, package);
    let mut ops = Vec::new();
    for (index, key) in scoped.keys.callables[..scoped.scope.declaration_count()]
        .iter()
        .enumerate()
    {
        let Some(function) = scoped.scope.host_callable_function(index) else {
            continue;
        };
        ops.push(host_op_from_function(key, function));
    }
    ops.sort();
    ops.dedup();
    ops
}

/// The host operations that calling the entry named `entry` in `file` can reach.
pub fn required_ops(
    db: &dyn Db,
    package: super::PackageData,
    file: super::SourceFile,
    entry: &str,
) -> Result<Vec<HostOp>, super::RunError> {
    let inputs = &super::package_inputs(db, package).files;
    let module = inputs
        .iter()
        .position(|&input| input == file)
        .and_then(|index| super::package_modules(db, package).get(index))
        .ok_or_else(|| super::RunError::MissingEntry(entry.to_owned()))?;
    let module_path = module.path(db);
    let candidates: Vec<_> = super::package_functions(db, package)
        .iter()
        .copied()
        .filter(|function| {
            let key = function.key(db);
            key.module == *module_path
                && key.name == entry
                && key.kind == super::CallableKind::Function
        })
        .collect();
    let function = match candidates.as_slice() {
        [] => return Err(super::RunError::MissingEntry(entry.to_owned())),
        [function] => *function,
        _ => {
            return Err(super::RunError::InvalidEntry(format!(
                "`{entry}` is overloaded; the entry must be a single function"
            )));
        }
    };
    let declared = declared_ops(db, package);
    let by_key: std::collections::BTreeMap<_, _> = declared
        .iter()
        .map(|op| (op.callable.clone(), op.clone()))
        .collect();
    let mut required = Vec::new();
    for key in function_host_calls(db, function) {
        if let Some(op) = by_key.get(key) {
            required.push(op.clone());
        } else {
            required.push(HostOp {
                name: default_op_name(key),
                since: 1,
                callable: key.clone(),
            });
        }
    }
    required.sort();
    required.dedup();
    Ok(required)
}

/// Names among `required` that are absent from `implemented`.
pub fn missing_ops(required: &[HostOp], implemented: &[&str]) -> Vec<HostOp> {
    let implemented: BTreeSet<&str> = implemented.iter().copied().collect();
    required
        .iter()
        .filter(|op| !implemented.contains(op.name.as_str()))
        .cloned()
        .collect()
}

fn host_op_from_function(key: &CallableKey, function: &Function) -> HostOp {
    let (name, since) =
        parse_host_op_attr(&function.annotations).unwrap_or_else(|| (default_op_name(key), 1));
    HostOp {
        name,
        since,
        callable: key.clone(),
    }
}

fn default_op_name(key: &CallableKey) -> String {
    let module = key
        .module
        .rsplit_once("::")
        .map(|(_, rest)| rest)
        .unwrap_or(key.module.as_str());
    format!("{module}.{}", key.name)
}

fn parse_host_op_attr(annotations: &[Annotation]) -> Option<(String, i64)> {
    let annotation = annotations.iter().find(|annotation| {
        let name = annotation.name.text.as_str();
        name == "host::op" || name == "op" || name.ends_with("::host::op")
    })?;
    let AnnotationContent::Arguments(arguments) = &annotation.content else {
        return None;
    };
    let mut name = None;
    let mut since = 1_i64;
    for argument in arguments {
        match argument_label(argument) {
            Some("name") => name = string_arg(argument),
            Some("since") => {
                if let Some(value) = int_arg(argument) {
                    since = value;
                }
            }
            None if name.is_none() => name = string_arg(argument),
            _ => {}
        }
    }
    Some((name?, since))
}

fn argument_label(argument: &Argument) -> Option<&str> {
    argument.label.as_ref().map(|label| label.text.as_str())
}

fn string_arg(argument: &Argument) -> Option<String> {
    let Expr::String(literal) = argument.value.as_ref()? else {
        return None;
    };
    literal
        .text
        .strip_prefix('"')?
        .strip_suffix('"')
        .map(str::to_owned)
}

fn int_arg(argument: &Argument) -> Option<i64> {
    let Expr::Integer(literal) = argument.value.as_ref()? else {
        return None;
    };
    literal.text.parse().ok()
}
