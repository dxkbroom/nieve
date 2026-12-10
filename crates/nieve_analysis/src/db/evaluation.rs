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

#[salsa::tracked(returns(ref), cycle_initial = reflection_cycle, cycle_fn = finish_evaluation)]
fn eval_const<'db>(
    db: &'db dyn Db,
    package: PackageData,
    key: ConstKey<'db>,
    early: bool,
) -> Result<Value, Error> {
    eval::evaluate_with_programs(
        key.expression(db),
        &|key| match key {
            ProgramKey::Literal(key) => {
                if early {
                    return callable_program(db, package, key, early)
                        .clone()
                        .ok_or(ErrorKind::InvalidLiteral);
                }
                let function = super::effects::function_for_body(db, package, key)
                    .ok_or(ErrorKind::InvalidLiteral)?;
                literal_body(db, function).clone()
            }
            ProgramKey::Attribute(key) if !early => attribute_program(db, package, key)
                .clone()
                .ok_or(ErrorKind::InvalidAttribute),
            ProgramKey::Constant(key) => constant_program(db, package, key, early)
                .clone()
                .ok_or(ErrorKind::Unsupported),
            ProgramKey::Callable(key) => callable_program(db, package, key, early)
                .clone()
                .ok_or(ErrorKind::InvalidCallable),
            ProgramKey::Attribute(_) => Err(ErrorKind::Unsupported),
        },
        &|name| {
            resource(
                db,
                super::SessionConfig::get(db),
                nieve_base::Name::new(name),
            )
            .clone()
        },
        &|request, ty, item, from| {
            super::reflection::inspect(db, package, request, ty, item, from, early)
        },
    )
}

fn reflection_cycle<'db>(
    db: &'db dyn Db,
    _id: salsa::Id,
    _last: Option<&Result<Value, Error>>,
    _package: PackageData,
    key: ConstKey<'db>,
    _early: bool,
) -> Result<Value, Error> {
    Err(Error {
        kind: ErrorKind::ReflectionCycle,
        span: key.expression(db).span.clone(),
    })
}

fn finish_evaluation<'db>(
    _db: &'db dyn Db,
    _cycle: &salsa::Cycle,
    _last: &Result<Value, Error>,
    value: Result<Value, Error>,
    _package: PackageData,
    _key: ConstKey<'db>,
    _early: bool,
) -> Result<Value, Error> {
    value
}
#[salsa::tracked(returns(ref))]
fn resource(db: &dyn Db, config: super::SessionConfig, name: nieve_base::Name) -> Option<Arc<str>> {
    config.resources(db).get(name.as_str()).cloned()
}

pub(super) fn evaluate_in_package(
    db: &dyn Db,
    package: PackageData,
    expression: Expression,
) -> Result<Value, Error> {
    eval_const(db, package, ConstKey::new(db, Arc::new(expression)), false).clone()
}

pub(super) fn evaluate_loader(
    db: &dyn Db,
    package: PackageData,
    expression: Expression,
) -> Result<Value, Error> {
    eval_const(db, package, ConstKey::new(db, Arc::new(expression)), true).clone()
}

#[salsa::tracked(returns(ref))]
fn callable_program(
    db: &dyn Db,
    package: PackageData,
    key: crate::semantic::BodyKey,
    early: bool,
) -> Option<Arc<Program>> {
    let scoped = if early {
        super::bootstrap_scope(db, package)
    } else {
        super::package_scope(db, package)
    };
    let index = scoped.scope.callable_position(key)?;
    let file = super::package_inputs(db, package).files[scoped.scope.declaration_file(index)];
    let path = scoped.scope.paths[index];
    let (_, item) = super::item_tree(db, file).callable_item(path)?;
    let declaration = path.item_function(super::item_ast(db, item).as_deref()?)?;
    scoped
        .scope
        .compile_bootstrap_callable(super::core_types(db), key, declaration)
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
    super::package_scope(db, package)
        .scope
        .compile_attribute_body(key, declaration, super::core_types(db))
}

#[salsa::tracked(returns(ref))]
fn constant_program(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
    early: bool,
) -> Option<Arc<Program>> {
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
    let scoped = if early {
        super::bootstrap_scope(db, package)
    } else {
        super::package_scope(db, package)
    };
    scoped
        .scope
        .compile_constant(key, binding, super::core_types(db))
}

/// The program of a literal callable, for the runner.
pub(super) fn literal_program(
    db: &dyn Db,
    function: FunctionId<'_>,
) -> Result<Arc<Program>, ErrorKind> {
    literal_body(db, function).clone()
}

pub(super) fn constant_program_for(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
) -> Result<Arc<Program>, ErrorKind> {
    constant_program(db, package, key, false)
        .clone()
        .ok_or(ErrorKind::Unsupported)
}

pub(super) fn attribute_program_for(
    db: &dyn Db,
    package: PackageData,
    key: ItemKey,
) -> Result<Arc<Program>, ErrorKind> {
    attribute_program(db, package, key)
        .clone()
        .ok_or(ErrorKind::InvalidAttribute)
}

pub(super) fn session_resource(db: &dyn Db, name: &str) -> Option<Arc<str>> {
    resource(
        db,
        super::SessionConfig::get(db),
        nieve_base::Name::new(name),
    )
    .clone()
}
