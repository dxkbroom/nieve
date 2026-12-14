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
    let program = |key| lookup_program(db, package, key, early);
    let expression = key.expression(db);
    let read_resource = |name: &str| {
        resource(
            db,
            super::SessionConfig::get(db),
            nieve_base::Name::new(name),
        )
        .clone()
    };
    let inspect = |request, ty: &crate::semantic::Type, item: Option<&Value>, from| {
        super::reflection::inspect(db, package, request, ty, item, from, early)
    };
    let baseline = eval::evaluate_with_programs(expression, &program, &read_resource, &inspect);
    // During migration the reference enforces existing limits and source diagnostics.
    if matches!(
        expression.kind,
        eval::Kind::Attribute(..)
            | eval::Kind::Call { .. }
            | eval::Kind::Local(_, Some(_))
            | eval::Kind::Block(..)
            | eval::Kind::If { .. }
            | eval::Kind::Match(..)
            | eval::Kind::WriteBack { .. }
            | eval::Kind::Invoke(..)
            | eval::Kind::List(..)
            | eval::Kind::Map(..)
            | eval::Kind::Record(..)
            | eval::Kind::Field(..)
            | eval::Kind::Reflect { .. }
    ) && let Some(actual) = eval::vm::evaluate(expression, &program, &read_resource, &inspect)
        && actual == baseline
    {
        return actual;
    }
    baseline
}

pub(super) fn lookup_program(
    db: &dyn Db,
    package: PackageData,
    key: ProgramKey,
    early: bool,
) -> Result<Arc<Program>, ErrorKind> {
    match key {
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
    }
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

#[cfg(test)]
mod vm_tests {
    use nieve_base::{Name, VfsPath};
    use salsa::{Durability, Setter};

    use super::*;
    use crate::db::{Database, PackageKind, SourceFile, load_core, package_inputs};

    #[test]
    fn vm_projects_the_checked_shared_formatter() {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let source = include_str!("../../../../tests/support/comptime_formatter.nv");
        let file = SourceFile::parsed(
            &db,
            VfsPath::in_memory("/workspace/formatter.nv"),
            source.into(),
            Durability::LOW,
        );
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/workspace"),
            PackageKind::Detached,
            None,
            vec![file],
        );
        config.set_packages(&mut db).to(vec![package]);
        let evaluate = |db: &Database, expected: &str| {
            let file_index = package_inputs(db, package)
                .files
                .iter()
                .position(|&input| input == file)
                .unwrap();
            let attribute = ItemKey::attribute(file_index, Name::new("verify"), 0);
            let expression = Expression {
                span: 0..0,
                kind: eval::Kind::Attribute(attribute, vec![Some(Value::String(expected.into()))]),
            };
            assert_eq!(
                eval::vm::evaluate(
                    &expression,
                    &|key| lookup_program(db, package, key, false),
                    &|_| None,
                    &|_, _, _, _| Err(ErrorKind::InvalidReflection),
                ),
                Some(Ok(Value::String(expected.into())))
            );
        };
        evaluate(&db, "[old][number]");
        let start = source.find("builder.append(\"[\");").unwrap() + "builder.append(\"".len();
        assert!(file.edit_text(&mut db, start..start + 1, "{"));
        evaluate(&db, "{old]{number]");
    }

    #[test]
    fn vm_reflection_reads_the_current_field_shape() {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let source = include_str!("../../../../examples/semantics/valid/reflect_shapes.nv");
        let file = SourceFile::parsed(
            &db,
            VfsPath::in_memory("/workspace/reflection.nv"),
            source.into(),
            Durability::LOW,
        );
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/workspace"),
            PackageKind::Detached,
            None,
            vec![file],
        );
        config.set_packages(&mut db).to(vec![package]);
        let check = |db: &Database, expected: &str| {
            let index = package_inputs(db, package)
                .files
                .iter()
                .position(|&input| input == file)
                .unwrap();
            let expression = Expression {
                span: 0..0,
                kind: eval::Kind::Attribute(
                    ItemKey::attribute(index, Name::new("fields"), 0),
                    vec![],
                ),
            };
            let value = eval::vm::evaluate(
                &expression,
                &|key| lookup_program(db, package, key, false),
                &|_| None,
                &|request, ty, item, from| {
                    super::super::reflection::inspect(db, package, request, ty, item, from, false)
                },
            );
            let Some(Ok(Value::List(items))) = value else {
                panic!("expected reflected fields: {value:?}");
            };
            let [Value::Record { fields, .. }] = items.as_slice() else {
                panic!("expected one reflected field: {items:?}");
            };
            assert_eq!(fields[0].1, Value::String(expected.into()));
            assert!(matches!(fields[3].1, Value::FieldRef { .. }));
        };
        check(&db, "value");
        let start = source.find("value: T").unwrap();
        assert!(file.edit_text(&mut db, start..start + "value".len(), "updated"));
        check(&db, "updated");
    }

    #[test]
    fn vm_reads_only_resources_from_the_current_snapshot() {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/workspace"),
            PackageKind::Detached,
            None,
            Vec::new(),
        );
        let name = Name::new("catalog");
        let span = 2..9;
        let expression = Expression {
            span: span.clone(),
            kind: eval::Kind::Invoke(
                eval::Intrinsic::ReadResource,
                vec![Expression {
                    span,
                    kind: eval::Kind::Value(Value::Resource(name)),
                }],
            ),
        };
        let run = |db: &Database| {
            eval::vm::evaluate(
                &expression,
                &|_| Err(ErrorKind::Unsupported),
                &|resource_name| resource(db, config, Name::new(resource_name)).clone(),
                &|_, _, _, _| Err(ErrorKind::InvalidReflection),
            )
        };
        assert_eq!(
            run(&db),
            Some(Err(Error {
                kind: ErrorKind::MissingResource("catalog".into()),
                span: 2..9,
            }))
        );
        for text in ["first", "second"] {
            config
                .set_resources(&mut db)
                .to([(name.to_string(), Arc::<str>::from(text))].into());
            let expected = Value::String(text.into());
            assert_eq!(run(&db), Some(Ok(expected.clone())));
            assert_eq!(
                evaluate_in_package(&db, package, expression.clone()),
                Ok(expected)
            );
        }
    }
}

#[cfg(test)]
mod eligibility_tests {
    use crate::test_support::Analyzed;

    #[test]
    fn compile_time_helpers_need_an_explicit_promise_across_packages() {
        let main = r#"
            #![scope::import(library::numbers, members: [adjust])]

            attribute checked(_ value: Int) -> Int { value }

            #[checked(adjust(7))]
            function example() -> Unit {}
        "#;
        let manifest = r#"
            #![project::package(app)]
            #![project::dependency(library, source: workspace())]
        "#;
        let helper = r#"
            function increment(_ value: Int) -> Int { add(value, 1) }

            pub function adjust(_ value: Int) -> Int { increment(value) }
        "#;
        let analyze = |helper: &str| {
            let analysis = Analyzed::package(
                &[
                    ("/ws/workspace.nv", ""),
                    ("/ws/app/package.nv", manifest),
                    ("/ws/app/src/main.nv", main),
                    ("/ws/library/package.nv", "#![project::package(library)]"),
                    ("/ws/library/src/numbers.nv", helper),
                ],
                "/ws/app",
            );
            let main = analysis.file("main.nv");
            analysis.analysis().diagnostics(main).to_vec()
        };
        let rejected = analyze(helper);
        assert_eq!(rejected.len(), 1, "{rejected:?}");
        assert_eq!(rejected[0].code, "nv::annotation::non_constant_argument");
        let promised = helper.replace(
            "pub function adjust",
            "#[meta::comptime]\npub function adjust",
        );
        let diagnostics = analyze(&promised);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
}
