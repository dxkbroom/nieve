//! Signature and struct queries: their values, and that body edits leave them cached.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use indoc::{formatdoc, indoc};
use nieve_analysis::db::{
    CallableKey, CallableKind, Db, FieldData, FunctionId, FunctionSignature, ParameterSignature,
    VariantData, VariantPayload, enum_data, function_signature, methods_named, package_enums,
    package_functions, package_structs, struct_data,
};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageKind, Session, Snapshot, StdVfs};

fn signature(snapshot: &Snapshot, package: super::PackageData, name: &str) -> FunctionSignature {
    package_functions(&snapshot.db, package)
        .iter()
        .filter_map(|&function| function_signature(&snapshot.db, function).clone())
        .find(|signature| signature.name.as_deref() == Some(name))
        .unwrap()
}

fn parameter(label: Option<&str>, binding: &str, ty: &str) -> ParameterSignature {
    ParameterSignature {
        label: label.map(str::to_owned),
        binding: Some(binding.to_owned()),
        ty: Some(ty.to_owned()),
        has_default: false,
        mutable: false,
    }
}

#[test]
fn signatures_and_struct_shapes_come_from_the_package_scope() {
    let mut session = Session::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/packages/upload_client");
    let package = session.load_package(&root).unwrap();
    let snapshot = session.snapshot();
    let db = &snapshot.db;

    let checked = signature(&snapshot, package, "checked_length");
    assert_eq!(
        checked.parameters,
        vec![
            parameter(None, "start", "Int"),
            parameter(None, "end_exclusive", "Int")
        ]
    );
    assert_eq!(checked.return_type.as_deref(), Some("Int"));
    assert_eq!(checked.error_type.as_deref(), Some("InvalidRange"));
    assert_eq!(checked.initializer_of, None);
    assert_eq!(
        checked.declared_type,
        "function(_ start: Int, _ end_exclusive: Int) -> Int throws InvalidRange"
    );
    assert_eq!(
        signature(&snapshot, package, "validate_chunk").declared_type,
        "function(offset: Int, length: Int) -> Unit"
    );
    assert!(!checked.public);

    let (chunk_id, chunk) = package_structs(db, package)
        .iter()
        .filter_map(|&id| Some((id, struct_data(db, id).clone()?)))
        .find(|(_, data)| data.name == "UploadChunk")
        .unwrap();
    assert!(chunk.public);
    let field = |name: &str, mutable, has_default| FieldData {
        name: Some(name.to_owned()),
        ty: Some("Int".to_owned()),
        mutable,
        has_default,
    };
    assert_eq!(
        chunk.fields,
        vec![
            field("offset", false, false),
            field("length", false, false),
            field("attempts_made", true, true)
        ]
    );
    assert_eq!(chunk.initializers.len(), 2);
    assert!(
        chunk
            .initializers
            .iter()
            .all(|key| key.name == "UploadChunk"
                && key.kind == CallableKind::Initializer
                && key.module == chunk.module)
    );
    assert_eq!(
        chunk
            .initializers
            .iter()
            .map(|key| key.overload)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    let initializers: Vec<_> = chunk
        .initializers
        .iter()
        .map(|key| {
            function_signature(db, FunctionId::new(db, package, key.clone()))
                .clone()
                .unwrap()
        })
        .collect();
    assert_eq!(
        initializers[1].parameters,
        vec![
            parameter(Some("start"), "start", "Int"),
            parameter(Some("end_exclusive"), "end_exclusive", "Int")
        ]
    );
    assert!(
        initializers
            .iter()
            .all(
                |initializer| initializer.initializer_of.as_ref() == Some(chunk_id.key(db))
                    && initializer.error_type.as_deref() == Some("InvalidRange")
            )
    );
}

#[test]
fn declared_function_types_include_labels_and_omit_defaults() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(
        path,
        indoc! {r#"
            function greet(to name: String) -> String {
                name
            }

            function shout(_ text: String) -> String {
                text
            }

            function connect(host: String, port: Int = 443) -> String {
                host
            }
        "#}
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    assert_eq!(
        signature(&snapshot, package, "greet").declared_type,
        "function(to name: String) -> String"
    );
    assert_eq!(
        signature(&snapshot, package, "shout").declared_type,
        "function(_ text: String) -> String"
    );
    assert_eq!(
        signature(&snapshot, package, "connect").declared_type,
        "function(host: String, port: Int) -> String"
    );
}

#[test]
fn an_unrelated_signature_change_reuses_the_constant_evaluation() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |operand: i32, other: &str| {
        formatdoc! {r#"
        attribute score(_ value: Int);
        #[score(add(2, {operand}))]
        function scored() -> Int {{ 1 }}
        {other}
    "#}
    };
    let file = session.set_file_text(
        path.clone(),
        source(3, "function other() -> Int { 1 }").into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        assert!(
            session
                .snapshot()
                .diagnostics(package, file)
                .unwrap()
                .unwrap()
                .is_empty()
        );
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some(database_key),
                _ => None,
            })
            .map(|key| {
                salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index())
                    .into_owned()
            })
            .collect::<Vec<_>>()
    };
    assert!(read(&session).iter().any(|query| query == "eval_const"));

    session.set_file_text(
        path.clone(),
        source(3, "function other() -> Bool { true }").into(),
    );
    let executed = read(&session);
    assert!(executed.iter().any(|query| query == "package_scope"));
    assert!(
        !executed.iter().any(|query| query == "eval_const"),
        "{executed:?}"
    );

    session.set_file_text(path, source(4, "function other() -> Bool { true }").into());
    assert!(read(&session).iter().any(|query| query == "eval_const"));
}

#[test]
fn a_literal_rechecks_only_when_its_compile_time_body_changes() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |body: &str, other: &str| {
        formatdoc! {r#"
            literal message(_ source: nv::lang::literals::TextLiteral) -> String throws String {{
                {body}
            }}

            function greeting() -> String {{ #:message("hello") }}
            {other}
        "#}
    };
    let file = session.set_file_text(
        path.clone(),
        source(
            "nv::lang::literals::decode_text(source)",
            "function other() -> Int { 1 }",
        )
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        let diagnostics = session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap();
        let evaluated = std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .any(|event| match event.kind {
                EventKind::WillExecute { database_key } => {
                    salsa::Database::ingredient_debug_name(
                        &session.db,
                        database_key.ingredient_index(),
                    ) == "eval_const"
                }
                _ => false,
            });
        (diagnostics, evaluated)
    };
    let (diagnostics, evaluated) = read(&session);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(evaluated);

    let other = "function other() -> Bool { true }";
    session.set_file_text(
        path.clone(),
        source("nv::lang::literals::decode_text(source)", other).into(),
    );
    let (diagnostics, evaluated) = read(&session);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(!evaluated);

    let edited = source(r#"throw("invalid input")"#, other);
    session.set_file_text(path, edited.clone().into());
    let (diagnostics, evaluated) = read(&session);
    assert!(evaluated);
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(diagnostic.code, "nv::semantic::literal_thrown");
    assert!(diagnostic.message.contains("invalid input"));
    assert_eq!(&edited[diagnostic.span.clone()], r#"#:message("hello")"#);
}

#[test]
fn recursive_literal_evaluation_reports_the_limit_at_the_caller() {
    let mut session = Session::new();
    let source = indoc! {r#"
        literal looping(_ source: nv::lang::literals::TextLiteral) -> String {
            #:looping("inside")
        }

        function read() -> String { #:looping("outside") }
    "#};
    let file = session.set_file_text(VfsPath::in_memory("/memory/main.nv"), source.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let diagnostics = session
        .snapshot()
        .diagnostics(package, file)
        .unwrap()
        .unwrap();
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(diagnostic.code, "nv::eval::limit");
    assert_eq!(&source[diagnostic.span.clone()], r#"#:looping("outside")"#);
}

#[test]
fn editing_a_body_leaves_signatures_cached() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |parameters: &str, body: &str| {
        formatdoc! {r#"
            struct Point {{ x: Int }}

            function helper({parameters}) -> Int {{ {body} }}

            function main() -> Int {{ helper(value: 1) }}
        "#}
    };
    let file = session.set_file_text(path.clone(), source("value: Int", "value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        let snapshot = session.snapshot();
        let helper = signature(&snapshot, package, "helper");
        let main = signature(&snapshot, package, "main");
        for &id in package_structs(&snapshot.db, package) {
            let _ = struct_data(&snapshot.db, id);
        }
        (helper, main)
    };
    let executed = |session: &Session| -> Vec<String> {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some(database_key),
                _ => None,
            })
            .map(|key| {
                salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index())
                    .into_owned()
            })
            .collect()
    };
    let (_, main) = read(&session);
    assert!(executed(&session).contains(&"function_signature".to_owned()));

    session.set_file_text(
        path.clone(),
        source(
            "value: Int",
            indoc! {r#"
            let copied: Int = value;
                copied"#},
        )
        .into(),
    );
    let (helper, unchanged) = read(&session);
    let ran = executed(&session);
    for query in ["package_scope", "function_signature", "struct_data"] {
        assert!(!ran.contains(&query.to_owned()), "{query}: {ran:?}");
    }
    assert_eq!(
        helper.parameters,
        vec![parameter(Some("value"), "value", "Int")]
    );
    assert_eq!(unchanged, main);

    session.set_file_text(path, source("value: Int, scale: Int", "value").into());
    let (helper, unchanged) = read(&session);
    let ran = executed(&session);
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "function_signature")
            .count(),
        1,
        "{ran:?}"
    );
    assert!(!ran.iter().any(|query| query == "struct_data"), "{ran:?}");
    assert_eq!(helper.parameters.len(), 2);
    assert_eq!(unchanged, main);
}

/// Reads only a signature, so it re-runs only when that signature's value changes.
#[salsa::tracked(returns(copy))]
fn arity<'db>(db: &'db dyn Db, function: FunctionId<'db>) -> usize {
    function_signature(db, function)
        .as_ref()
        .map_or(0, |signature| signature.parameters.len())
}

fn find_function<'db>(db: &'db dyn Db, package: super::PackageData, name: &str) -> FunctionId<'db> {
    package_functions(db, package)
        .iter()
        .copied()
        .find(|&function| function.key(db).name == name)
        .unwrap()
}

#[test]
fn function_ids_survive_inserting_a_function_above() {
    use salsa::plumbing::AsId;

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |extra: &str| {
        formatdoc! {r#"
            {extra}function helper(value: Int) -> Int {{ value }}

            function main() -> Int {{ helper(value: 1) }}
        "#}
    };
    let file = session.set_file_text(path.clone(), source("").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let ids = |snapshot: &Snapshot| {
        let db = &snapshot.db;
        let helper = find_function(db, package, "helper");
        let main = find_function(db, package, "main");
        let position = package_functions(db, package)
            .iter()
            .position(|&function| function == helper)
            .unwrap();
        assert_eq!(arity(db, helper), 1);
        assert_eq!(arity(db, main), 0);
        (helper.as_id(), main.as_id(), position)
    };
    let (helper, main, before) = {
        let snapshot = session.snapshot();
        assert_eq!(
            *find_function(&snapshot.db, package, "helper").key(&snapshot.db),
            CallableKey {
                module: "/memory/main.nv".to_owned(),
                name: "helper".to_owned(),
                kind: CallableKind::Function,
                overload: 0,
            }
        );
        ids(&snapshot)
    };
    log.lock().unwrap().clear();

    session.set_file_text(
        path,
        source("function inserted(a: Int, b: Int) -> Int { a }\n\n").into(),
    );
    let snapshot = session.snapshot();
    let after = ids(&snapshot);
    assert_ne!(after.2, before, "the helper moved");
    assert_eq!((after.0, after.1), (helper, main), "same interned ids");
    assert_eq!(
        arity(
            &snapshot.db,
            find_function(&snapshot.db, package, "inserted")
        ),
        2
    );
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&snapshot.db, key.ingredient_index())
                .into_owned()
        })
        .collect();
    assert_eq!(
        ran.iter().filter(|query| *query == "arity").count(),
        1,
        "only the new function's arity runs: {ran:?}"
    );
}

/// Reads only a module's scope.
#[salsa::tracked(returns(copy))]
fn visible_callables<'db>(db: &'db dyn Db, module: nieve_analysis::db::ModuleId<'db>) -> usize {
    nieve_analysis::db::module_scope(db, module).callables.len()
}

#[test]
fn module_scopes_cut_off_changes_to_other_modules() {
    use nieve_analysis::db::{ModuleId, module_scope};

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let a = VfsPath::in_memory("/memory/a.nv");
    let b = VfsPath::in_memory("/memory/b.nv");
    let a_file = session.set_file_text(
        a,
        indoc! {r#"
            struct Point { x: Int }

            function helper(value: Int) -> Int { value }
        "#}
        .into(),
    );
    let b_file = session.set_file_text(b.clone(), "function other() -> Int { 1 }\n".into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![a_file, b_file],
    );
    let counts = |snapshot: &Snapshot| {
        let db = &snapshot.db;
        let a = ModuleId::new(db, package, "/memory/a.nv".to_owned());
        let b = ModuleId::new(db, package, "/memory/b.nv".to_owned());
        (visible_callables(db, a), visible_callables(db, b))
    };
    let before = {
        let snapshot = session.snapshot();
        let db = &snapshot.db;
        let scope = module_scope(db, ModuleId::new(db, package, "/memory/a.nv".to_owned()));
        assert_eq!(
            scope.callables["helper"],
            [CallableKey {
                module: "/memory/a.nv".to_owned(),
                name: "helper".to_owned(),
                kind: CallableKind::Function,
                overload: 0,
            }]
        );
        assert_eq!(scope.types["Point"], "Point");
        counts(&snapshot)
    };
    log.lock().unwrap().clear();

    session.set_file_text(
        b,
        indoc! {r#"
            function other() -> Int { 1 }

            function another() -> Int { 2 }
        "#}
        .into(),
    );
    let snapshot = session.snapshot();
    let after = counts(&snapshot);
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1 + 1);
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&snapshot.db, key.ingredient_index())
                .into_owned()
        })
        .collect();
    assert!(ran.contains(&"package_scope".to_owned()), "{ran:?}");
    assert_eq!(
        ran.iter().filter(|query| *query == "module_scope").count(),
        1,
        "{ran:?}"
    );
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "visible_callables")
            .count(),
        1,
        "only the edited module's dependents re-run: {ran:?}"
    );
}

#[test]
fn module_scope_reexecutes_for_an_imported_overload() {
    use nieve_analysis::db::{ModuleId, constant_type, module_scope};
    use nieve_base::Name;

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let manifest = session.set_file_text(
        VfsPath::in_memory("/app/package.nv"),
        "#![project::package(app)]\n".into(),
    );
    let source_path = VfsPath::in_memory("/app/src/defs.nv");
    let source = session.set_file_text(
        source_path.clone(),
        indoc! {"
            pub function read(value: Int) -> Int { value }
            const VALUE: Int = 1;
        "}
        .into(),
    );
    let importer = session.set_file_text(
        VfsPath::in_memory("/app/src/main.nv"),
        indoc! {"
            #![scope::import(defs, members: [read])]
            function main() -> Int { read(value: 1) }
        "}
        .into(),
    );
    let other = session.set_file_text(
        VfsPath::in_memory("/app/src/other.nv"),
        "function other() -> Int { 0 }\n".into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/app"),
        PackageKind::User,
        Some(manifest),
        vec![source, importer, other],
    );
    let read = |session: &Session| {
        let snapshot = session.snapshot();
        let db = &snapshot.db;
        let defs = ModuleId::new(db, package, "app::defs".to_owned());
        assert_eq!(
            constant_type(db, defs, Name::new("VALUE")).as_deref(),
            Some("Int")
        );
        ["defs", "main", "other"].map(|module| {
            module_scope(db, ModuleId::new(db, package, format!("app::{module}")))
                .callables
                .get("read")
                .map_or(0, Vec::len)
        })
    };
    let runs = |session: &Session| {
        super::scope_tests::executed(session, &log)
            .into_iter()
            .filter(|name| name == "module_scope")
            .count()
    };
    assert_eq!(read(&session), [1, 1, 0]);
    assert_eq!(runs(&session), 3);

    session.set_file_text(
        source_path.clone(),
        indoc! {"
            pub function read(value: Int) -> Int { add(value, 1) }
            const VALUE: Int = 1;
        "}
        .into(),
    );
    assert_eq!(read(&session), [1, 1, 0]);
    assert_eq!(runs(&session), 0);

    session.set_file_text(
        source_path,
        indoc! {"
            pub function read(value: Int) -> Int { add(value, 1) }
            pub function read(_ value: Int) -> Int { value }
            const VALUE: Int = 1;
        "}
        .into(),
    );
    assert_eq!(read(&session), [2, 2, 0]);
    assert_eq!(runs(&session), 2);
}

#[salsa::tracked(returns(copy))]
fn ordinary_overload_count<'db>(
    db: &'db dyn Db,
    module: nieve_analysis::db::ModuleId<'db>,
    name: nieve_base::Name,
) -> usize {
    nieve_analysis::db::items_named(db, module, name).len()
}

#[salsa::tracked(returns(copy))]
fn operation_overload_count<'db>(
    db: &'db dyn Db,
    module: nieve_analysis::db::ModuleId<'db>,
    name: nieve_base::Name,
) -> Option<usize> {
    nieve_analysis::db::operation_overloads(db, module, name)
        .as_ref()
        .map(Vec::len)
}

#[test]
fn an_unrelated_overload_keeps_consumers_of_other_names_cached() {
    use nieve_analysis::db::ModuleId;
    use nieve_base::Name;

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = indoc! {"
        function read(value: Int) -> Int { value }
        function other(value: Int) -> Int { value }
    "};
    let file = session.set_file_text(path.clone(), source.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        let snapshot = session.snapshot();
        let db = &snapshot.db;
        let module = ModuleId::new(db, package, "/memory/main.nv".to_owned());
        (
            ordinary_overload_count(db, module, Name::new("read")),
            ordinary_overload_count(db, module, Name::new("other")),
            operation_overload_count(db, module, Name::new("add")).unwrap(),
        )
    };
    let before = read(&session);
    assert_eq!((before.0, before.1), (1, 1));
    assert!(before.2 > 0);
    super::scope_tests::executed(&session, &log);

    assert_eq!(
        session.edit_file(
            &path,
            source.len()..source.len(),
            "function other(_ value: Int) -> Int { value }\n",
        ),
        Some(file)
    );
    assert_eq!(read(&session), (before.0, before.1 + 1, before.2));
    let ran = super::scope_tests::executed(&session, &log);
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "ordinary_overload_count")
            .count(),
        1,
        "{ran:?}"
    );
    assert!(
        !ran.iter().any(|query| query == "operation_overload_count"),
        "{ran:?}"
    );
}

fn user_struct<'db>(
    db: &'db dyn Db,
    package: super::PackageData,
) -> (
    nieve_analysis::db::StructId<'db>,
    nieve_analysis::db::StructData,
) {
    package_structs(db, package)
        .iter()
        .filter_map(|&id| Some((id, struct_data(db, id).clone()?)))
        .find(|(_, data)| data.name == "User")
        .unwrap()
}

#[test]
fn inherent_methods_are_visible_on_the_struct() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(
        path,
        indoc! {r#"
            struct User {
                name: String,
            }

            impl User {
                function new(_ name: String) -> User {
                    User(name: name)
                }

                function display_name(self) -> String {
                    self.name
                }
            }
        "#}
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let (id, user) = user_struct(db, package);
    assert_eq!(
        user.methods
            .iter()
            .map(|key| (key.name.as_str(), key.kind))
            .collect::<Vec<_>>(),
        [("display_name", CallableKind::Method)]
    );
    assert_eq!(
        user.associated_functions
            .iter()
            .map(|key| (key.name.as_str(), key.kind))
            .collect::<Vec<_>>(),
        [("new", CallableKind::AssociatedFunction)]
    );
    assert_eq!(
        methods_named(db, id, nieve_base::Name::new("display_name"))
            .iter()
            .map(|key| key.kind)
            .collect::<Vec<_>>(),
        [CallableKind::Method]
    );
    let method = signature(&snapshot, package, "display_name");
    assert_eq!(method.parameters, vec![parameter(None, "self", "User")]);
    assert_eq!(method.declared_type, "function(_ self: User) -> String");
    let associated = signature(&snapshot, package, "new");
    assert_eq!(associated.declared_type, "function(_ name: String) -> User");
    assert!(
        snapshot
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn inherent_methods_are_visible_on_the_enum() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(
        path,
        indoc! {r#"
            enum Slot {
                Empty,
                Filled,
            }

            impl Slot {
                function is_empty(self) -> Bool {
                    true
                }
            }
        "#}
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let slot = package_enums(db, package)
        .iter()
        .filter_map(|&id| enum_data(db, id).clone())
        .find(|data| data.name == "Slot")
        .unwrap();
    assert_eq!(
        slot.methods
            .iter()
            .map(|key| (key.name.as_str(), key.kind))
            .collect::<Vec<_>>(),
        [("is_empty", CallableKind::Method)]
    );
    let method = signature(&snapshot, package, "is_empty");
    assert_eq!(method.parameters, vec![parameter(None, "self", "Slot")]);
    assert!(
        snapshot
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_impl_in_another_package_is_an_error() {
    let mut session = Session::new();
    let imaging_manifest = session.set_file_text(
        VfsPath::in_memory("/memory/ws/imaging/package.nv"),
        "#![project::package(imaging)]\n".into(),
    );
    let imaging_lib = session.set_file_text(
        VfsPath::in_memory("/memory/ws/imaging/src/lib.nv"),
        indoc! {r#"
            pub struct Point {
                x: Int,
            }
        "#}
        .into(),
    );
    let imaging = session.set_package(
        VfsPath::in_memory("/memory/ws/imaging"),
        PackageKind::User,
        Some(imaging_manifest),
        vec![imaging_lib],
    );
    let app_manifest = session.set_file_text(
        VfsPath::in_memory("/memory/ws/app/package.nv"),
        indoc! {r#"
            #![project::package(app)]
            #![project::dependency(imaging, source: workspace())]
        "#}
        .into(),
    );
    let app_main = session.set_file_text(
        VfsPath::in_memory("/memory/ws/app/src/main.nv"),
        indoc! {r#"
            #![scope::import(imaging::lib, types: [Point])]

            impl Point {
                function label(self) -> String {
                    "guest"
                }
            }
        "#}
        .into(),
    );
    let app = session.set_package(
        VfsPath::in_memory("/memory/ws/app"),
        PackageKind::User,
        Some(app_manifest),
        vec![app_main],
    );
    let workspace_manifest = session.set_file_text(
        VfsPath::in_memory("/memory/ws/workspace.nv"),
        "// workspace\n".into(),
    );
    session.set_workspace(
        VfsPath::in_memory("/memory/ws"),
        Some(workspace_manifest),
        vec![imaging, app],
    );
    let snapshot = session.snapshot();
    let codes: Vec<_> = snapshot
        .diagnostics(app, app_main)
        .unwrap()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert_eq!(codes, ["nv::semantic::inherent_impl"], "{codes:?}");
}

#[test]
fn enum_shapes_come_from_the_package_scope() {
    use nieve_analysis::db::{ModuleId, module_scope};

    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = indoc! {"
        pub enum Slot<T> {
            Empty,
            Filled(T),
            Moved { x: Int, y: Int },
        }

        function helper(value: Int) -> Int { value }
    "};
    let file = session.set_file_text(path, source.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let (id, slot) = package_enums(db, package)
        .iter()
        .filter_map(|&id| Some((id, enum_data(db, id).clone()?)))
        .find(|(_, data)| data.name == "Slot")
        .unwrap();
    assert!(slot.public);
    assert_eq!(slot.type_parameters, ["T"]);
    assert_eq!(id.key(db).module, "/memory/main.nv");
    assert_eq!(
        slot.variants,
        vec![
            VariantData {
                name: Some("Empty".to_owned()),
                payload: VariantPayload::Unit,
            },
            VariantData {
                name: Some("Filled".to_owned()),
                payload: VariantPayload::Positional {
                    ty: Some("T".to_owned()),
                },
            },
            VariantData {
                name: Some("Moved".to_owned()),
                payload: VariantPayload::Named {
                    fields: vec![
                        FieldData {
                            name: Some("x".to_owned()),
                            ty: Some("Int".to_owned()),
                            mutable: false,
                            has_default: false,
                        },
                        FieldData {
                            name: Some("y".to_owned()),
                            ty: Some("Int".to_owned()),
                            mutable: false,
                            has_default: false,
                        },
                    ],
                },
            },
        ]
    );
    let scope = module_scope(db, ModuleId::new(db, package, "/memory/main.nv".to_owned()));
    assert_eq!(scope.types.get("Slot").map(String::as_str), Some("Slot"));
}

#[test]
fn importing_an_enum_uses_the_types_selector() {
    use nieve_analysis::db::{ModuleId, module_scope};

    let mut session = Session::new();
    let manifest = session.set_file_text(
        VfsPath::in_memory("/app/package.nv"),
        "#![project::package(app)]\n".into(),
    );
    let defs = session.set_file_text(
        VfsPath::in_memory("/app/src/defs.nv"),
        indoc! {"
            pub enum Slot<T> {
                Empty,
                Filled(T),
            }

            enum Hidden {
                Secret,
            }
        "}
        .into(),
    );
    let importer = session.set_file_text(
        VfsPath::in_memory("/app/src/main.nv"),
        indoc! {"
            #![scope::import(defs, types: [Slot])]

            function hold(_ value: Slot<Int>) -> Slot<Int> {
                value
            }
        "}
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/app"),
        PackageKind::User,
        Some(manifest),
        vec![defs, importer],
    );
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let main = module_scope(db, ModuleId::new(db, package, "app::main".to_owned()));
    assert_eq!(main.types.get("Slot").map(String::as_str), Some("Slot"));
    assert!(!main.types.contains_key("Hidden"));
    assert_eq!(
        snapshot.diagnostics(package, importer).unwrap().unwrap(),
        Vec::<nieve_analysis::Diagnostic>::new()
    );

    let mut session = Session::new();
    let manifest = session.set_file_text(
        VfsPath::in_memory("/app/package.nv"),
        "#![project::package(app)]\n".into(),
    );
    let defs = session.set_file_text(
        VfsPath::in_memory("/app/src/defs.nv"),
        indoc! {"
            enum Hidden {
                Secret,
            }
        "}
        .into(),
    );
    let importer = session.set_file_text(
        VfsPath::in_memory("/app/src/main.nv"),
        indoc! {"
            #![scope::import(defs, types: [Hidden])]
        "}
        .into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/app"),
        PackageKind::User,
        Some(manifest),
        vec![defs, importer],
    );
    let codes: Vec<_> = session
        .snapshot()
        .diagnostics(package, importer)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert_eq!(codes, ["nv::semantic::private_member"]);
}

#[test]
fn editing_a_body_leaves_enum_data_cached() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |body: &str| {
        formatdoc! {r#"
            pub enum Slot<T> {{
                Empty,
                Filled(T),
            }}

            function helper(value: Int) -> Int {{ {body} }}
        "#}
    };
    let file = session.set_file_text(path.clone(), source("value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        let snapshot = session.snapshot();
        let db = &snapshot.db;
        let helper = signature(&snapshot, package, "helper");
        for &id in package_enums(db, package) {
            let _ = enum_data(db, id);
        }
        helper
    };
    let executed = |session: &Session| -> Vec<String> {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some(database_key),
                _ => None,
            })
            .map(|key| {
                salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index())
                    .into_owned()
            })
            .collect()
    };
    let _ = read(&session);
    executed(&session);

    session.set_file_text(
        path,
        source(indoc! {r#"
            let copied: Int = value;
                copied"#})
        .into(),
    );
    let helper = read(&session);
    let ran = executed(&session);
    for query in ["package_scope", "function_signature", "enum_data"] {
        assert!(!ran.contains(&query.to_owned()), "{query}: {ran:?}");
    }
    assert_eq!(
        helper.parameters,
        vec![parameter(Some("value"), "value", "Int")]
    );
}
