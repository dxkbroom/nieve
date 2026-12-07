//! Cache evaluation of the verified, closed compile-time expression.

use std::sync::Arc;

use crate::eval::{self, Error, Expression, Value};

use super::Db;

#[salsa::interned(debug)]
struct ConstKey<'db> {
    #[returns(ref)]
    expression: Arc<Expression>,
}

#[salsa::tracked(returns(ref))]
fn eval_const<'db>(db: &'db dyn Db, key: ConstKey<'db>) -> Result<Value, Error> {
    eval::evaluate(key.expression(db))
}

pub(super) fn evaluate(db: &dyn Db, expression: Expression) -> Result<Value, Error> {
    eval_const(db, ConstKey::new(db, Arc::new(expression))).clone()
}
