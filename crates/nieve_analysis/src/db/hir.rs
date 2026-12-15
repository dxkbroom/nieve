//! Per-callable HIR query. No package-wide index.

use std::sync::Arc;

use nieve_base::Name;
use nieve_ir::{HirFunction, hir::HirCallTarget};

use super::{
    CallableKey, Db, FunctionId,
    bodies::{body_callable, function_body, infer_body},
    function_signature,
};

/// Owned HIR for one checked callable, or `None` when the declaration has no body.
pub fn function_hir<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> &'db Option<Arc<HirFunction>> {
    &linked_function_hir(db, function).body
}

/// A chunk symbol for a resolved callable. The kind separates functions, methods and builders
/// that may share a module and name.
pub fn function_chunk_symbol(db: &dyn Db, function: FunctionId<'_>) -> Name {
    let key = function.key(db);
    Name::new(&format!(
        "{}::{}#{:?}:{}",
        key.module, key.name, key.kind, key.overload
    ))
}

/// The checked body and its immediate links. Host keys are kept verbatim for the public API.
#[derive(Debug, PartialEq, Eq)]
pub struct LinkedFunctionHir {
    pub body: Option<Arc<HirFunction>>,
    pub functions: Vec<CallableKey>,
    pub host_functions: Vec<(Name, CallableKey)>,
}

#[salsa::tracked(returns(ref))]
pub fn linked_function_hir<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> LinkedFunctionHir {
    let mut functions = Vec::new();
    let mut host_functions = Vec::new();
    let body = (|| {
        let block = function_body(db, function).as_ref()?;
        let info = body_callable(db, function).as_ref()?;
        let model = infer_body(db, function).0.as_ref()?;
        let signature = function_signature(db, function).as_ref()?;
        let package = function.package(db);
        let defaults = if signature
            .parameters
            .iter()
            .any(|parameter| parameter.has_default)
        {
            let scoped = super::package_scope(db, package);
            let index = function.position(db)?;
            scoped.scope.callable_parameters(index).map(|parameters| {
                (
                    parameters,
                    &scoped.models[scoped.scope.declaration_file(index)],
                )
            })
        } else {
            None
        };
        let hir = crate::semantic::lower_hir_function(
            function_chunk_symbol(db, function),
            signature,
            info,
            block,
            (model, defaults),
            &|expression| super::evaluation::evaluate_in_package(db, package, expression),
            &mut |body| {
                let callee = super::effects::function_for_body(db, package, body)?;
                let symbol = function_chunk_symbol(db, callee);
                let scope = &super::package_scope(db, package).scope;
                let index = callee.position(db)?;
                if let Some(hook) = scope.intrinsic_hook(index) {
                    return Some(HirCallTarget::Intrinsic(hook.into()));
                }
                if scope.is_host_callable(index) {
                    host_functions.push((symbol, callee.key(db).clone()));
                    return Some(HirCallTarget::Host(symbol));
                }
                if !has_body(db, callee) {
                    return None;
                }
                functions.push(callee.key(db).clone());
                let signature = function_signature(db, callee).as_ref()?;
                let mutable = signature
                    .parameters
                    .iter()
                    .enumerate()
                    .filter_map(|(index, parameter)| parameter.mutable.then_some(index))
                    .collect();
                Some(HirCallTarget::Function {
                    symbol,
                    mutable,
                    parameter_count: signature.parameters.len(),
                })
            },
        );
        Some(Arc::new(hir))
    })();
    LinkedFunctionHir {
        body,
        functions,
        host_functions,
    }
}

// A callee's body edits only invalidate callers when the body appears or disappears.
#[salsa::tracked]
fn has_body<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> bool {
    function_body(db, function).is_some()
}
