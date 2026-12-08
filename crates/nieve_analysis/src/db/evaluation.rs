//! Cache evaluation of the verified, closed compile-time expression.

use std::sync::Arc;

use crate::eval::{self, Error, ErrorKind, Expression, LiteralBody, Value};

use super::{Db, FunctionId, PackageData};

#[salsa::interned(debug)]
struct ConstKey<'db> {
    #[returns(ref)]
    expression: Arc<Expression>,
}

#[salsa::tracked(returns(ref))]
fn eval_const<'db>(
    db: &'db dyn Db,
    package: Option<PackageData>,
    key: ConstKey<'db>,
) -> Result<Value, Error> {
    eval::evaluate_with_literals(key.expression(db), &|key| {
        let package = package.ok_or(ErrorKind::InvalidLiteral)?;
        let function =
            super::effects::function_for_body(db, package, key).ok_or(ErrorKind::InvalidLiteral)?;
        literal_body(db, function).clone()
    })
}

pub(super) fn evaluate(db: &dyn Db, expression: Expression) -> Result<Value, Error> {
    eval_const(db, None, ConstKey::new(db, Arc::new(expression))).clone()
}

pub(super) fn evaluate_in_package(
    db: &dyn Db,
    package: PackageData,
    expression: Expression,
) -> Result<Value, Error> {
    eval_const(db, Some(package), ConstKey::new(db, Arc::new(expression))).clone()
}

#[salsa::tracked(returns(ref))]
fn literal_body<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Result<Arc<LiteralBody>, ErrorKind> {
    use super::bodies::{body_callable, body_owner, body_resolver, function_body, infer_body};
    let info = body_callable(db, function)
        .as_ref()
        .filter(|info| info.phase == crate::ast::CallablePhase::Literal)
        .ok_or(ErrorKind::InvalidLiteral)?;
    let (_, file) = body_owner(db, function).ok_or(ErrorKind::InvalidLiteral)?;
    let key = super::effects::callable_body_key(db, function).ok_or(ErrorKind::InvalidLiteral)?;
    let block = function_body(db, function)
        .as_ref()
        .ok_or(ErrorKind::InvalidLiteral)?;
    let model = infer_body(db, function)
        .0
        .as_ref()
        .ok_or(ErrorKind::InvalidLiteral)?;
    let resolver = body_resolver(db, function, key, file);
    crate::semantic::compile_literal_body(block, model, info, &resolver)
}
