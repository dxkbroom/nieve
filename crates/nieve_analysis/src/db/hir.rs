//! Per-callable HIR query. No package-wide index.

use std::sync::Arc;

use nieve_base::Name;
use nieve_ir::HirFunction;

use super::{
    Db, FunctionId,
    bodies::{body_callable, function_body, infer_body},
    function_signature,
};

/// Owned HIR for one checked callable, or `None` when the declaration has no body.
#[salsa::tracked(returns(ref))]
pub fn function_hir<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> Option<Arc<HirFunction>> {
    let block = function_body(db, function).as_ref()?;
    let info = body_callable(db, function).as_ref()?;
    let model = infer_body(db, function).0.as_ref()?;
    let signature = function_signature(db, function).clone()?;
    let name = Name::new(signature.name.as_deref().unwrap_or("_"));
    Some(Arc::new(crate::semantic::lower_hir_function(
        name,
        signature.declared_type,
        info,
        block,
        model,
    )))
}
