//! Cache evaluation of the verified, closed compile-time expression.

use std::sync::Arc;

use crate::eval::{self, Error, ErrorKind, Expression, Program, ProgramKey, Value};
use crate::semantic::{AttributeCompilation, ItemKey};

use super::{Db, FunctionId, PackageData};

#[salsa::interned(debug)]
struct ConstKey<'db> {
    #[returns(ref)]
    expression: Arc<Expression>,
}

#[salsa::tracked(returns(ref))]
fn eval_const<'db>(
    db: &'db dyn Db,
    package: PackageData,
    key: ConstKey<'db>,
) -> Result<Value, Error> {
    eval::evaluate_with_programs(key.expression(db), &|key| match key {
        ProgramKey::Literal(key) => {
            let function = super::effects::function_for_body(db, package, key)
                .ok_or(ErrorKind::InvalidLiteral)?;
            literal_body(db, function).clone()
        }
        ProgramKey::Attribute(key) => attribute_program(db, package, key)
            .clone()
            .ok_or(ErrorKind::InvalidAttribute),
        ProgramKey::Constant(key) => constant_program(db, package, key)
            .clone()
            .ok_or(ErrorKind::Unsupported),
    })
}

pub(super) fn evaluate_in_package(
    db: &dyn Db,
    package: PackageData,
    expression: Expression,
) -> Result<Value, Error> {
    eval_const(db, package, ConstKey::new(db, Arc::new(expression))).clone()
}

#[salsa::tracked(returns(ref))]
fn literal_body<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Result<Arc<Program>, ErrorKind> {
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

#[salsa::tracked(returns(ref))]
fn attribute_program(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<Arc<Program>> {
    attribute_body(db, package, key).as_ref()?.program.clone()
}

#[salsa::tracked(returns(ref), no_eq)]
pub(super) fn attribute_body(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
) -> Option<AttributeCompilation> {
    let file = *super::package_inputs(db, package)
        .files
        .get(key.file.index())?;
    let item = super::item_tree(db, file).attribute_item(key.name, key.ordinal)?;
    let crate::ast::Item::Attribute(declaration) = super::item_ast(db, item).as_deref()? else {
        return None;
    };
    declaration.body.as_ref()?;
    super::package_scope(db, package)
        .scope
        .compile_attribute_body(key, declaration, super::core_types(db))
}

#[salsa::tracked(returns(ref))]
fn constant_program(db: &dyn Db, package: PackageData, key: ItemKey) -> Option<Arc<Program>> {
    let file = *super::package_inputs(db, package)
        .files
        .get(key.file.index())?;
    let binding = super::item_tree(db, file)
        .ast
        .constants
        .iter()
        .filter(|binding| {
            binding
                .name
                .as_ref()
                .is_some_and(|name| name.text == key.name)
        })
        .nth(key.ordinal)?;
    super::package_scope(db, package)
        .scope
        .compile_constant(key, binding, super::core_types(db))
}
