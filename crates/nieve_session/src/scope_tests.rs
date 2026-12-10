//! The example corpus, and what body edits re-run.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use indoc::{formatdoc, indoc};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, StdVfs};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap()
}

fn source_files(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = walk(directory)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "nv"))
        .filter(|path| {
            !matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some("package.nv" | "workspace.nv")
            )
        })
        .collect();
    files.sort();
    files
}

fn walk(directory: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            paths.extend(walk(&path));
        } else {
            paths.push(path);
        }
    }
    paths
}

/// Every analysis unit in the examples: the bundled package, each package and workspace
/// member, the module example as one detached unit, and each syntax and semantics example on
/// its own.
pub(super) fn corpus(session: &mut Session) -> Vec<PackageData> {
    let examples = examples();
    let mut units = vec![session.core()];
    for name in ["basic", "cold_chain", "upload_client"] {
        units.push(
            session
                .load_package(&examples.join("packages").join(name))
                .unwrap(),
        );
    }
    let workspace = session
        .load_workspace(&examples.join("workspaces/resize"))
        .unwrap();
    units.extend(workspace.members(&session.db).iter().copied());
    let modules = examples.join("modules/basic");
    units.push(
        session
            .load_detached(&modules, &source_files(&modules))
            .unwrap(),
    );
    for group in ["syntax", "semantics"] {
        for path in source_files(&examples.join(group)) {
            units.push(
                session
                    .load_detached(path.parent().unwrap(), std::slice::from_ref(&path))
                    .unwrap(),
            );
        }
    }
    units
}

pub(super) fn executed(session: &Session, log: &Mutex<Vec<salsa::Event>>) -> Vec<String> {
    std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index()).into_owned()
        })
        .collect()
}

/// Assert counts for the queries relevant to an edit, including queries expected to stay cached.
fn assert_executions(ran: &[String], expected: &[(&str, usize)]) {
    for &(query, count) in expected {
        assert_eq!(
            ran.iter().filter(|name| *name == query).count(),
            count,
            "unexpected execution count for {query}; ran {ran:?}"
        );
    }
}

#[test]
fn bundled_collection_and_iteration_conformances_check() {
    let session = Session::new();
    let package = session.core();
    let snapshot = session.snapshot();
    for &file in snapshot.package_files(package) {
        let diagnostics = snapshot.diagnostics(package, file).unwrap().unwrap();
        assert!(
            diagnostics.is_empty(),
            "{:?}: {diagnostics:?}",
            snapshot.path(file)
        );
    }
}

#[test]
fn editing_a_body_does_not_recompute_the_package_scope() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = |body: &str| {
        formatdoc! {r#"
            function helper(value: Int) -> Int {{ {body} }}

            function main() -> Int {{ helper(value: 1) }}
        "#}
    };
    let file = session.set_file_text(path.clone(), text("value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let _ = session.snapshot().analysis(package).unwrap();
    let first = executed(&session, &log);
    assert!(first.contains(&"package_scope".to_owned()), "{first:?}");

    session.set_file_text(
        path.clone(),
        text(indoc! {r#"
            let copied: Int = value;
                copied"#})
        .into(),
    );
    let snapshot = session.snapshot();
    let diagnostics = snapshot.diagnostics(package, file).unwrap().unwrap();
    assert_eq!(diagnostics, Vec::new());
    let edited = executed(&session, &log);
    assert!(edited.contains(&"item_tree".to_owned()), "{edited:?}");
    // Diagnostics come from the edited file's own query; nothing merges the package's bodies.
    assert!(
        edited.contains(&"file_diagnostics".to_owned()),
        "{edited:?}"
    );
    assert!(
        !edited.contains(&"package_analysis".to_owned()),
        "{edited:?}"
    );
    assert!(!edited.contains(&"package_scope".to_owned()), "{edited:?}");

    // The `main` call now lies after a longer body; its position still resolves.
    let text = snapshot.text(file);
    let call = text.rfind("helper").unwrap();
    let (_, symbol) = snapshot
        .analysis(package)
        .unwrap()
        .symbol_at(nieve_analysis::FileId::new(0), call + 1)
        .unwrap();
    assert_eq!(symbol.definition, 9..15);
    drop(snapshot);

    session.set_file_text(
        path,
        indoc! {r#"
            function helper(value: Int, extra: Int) -> Int { value }

            function main() -> Int { helper(value: 1) }
        "#}
        .into(),
    );
    let _ = session.snapshot().analysis(package).unwrap();
    let signature = executed(&session, &log);
    assert!(
        signature.contains(&"package_scope".to_owned()),
        "{signature:?}"
    );
}

#[test]
fn editing_one_body_reresolves_only_that_body() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = |body: &str| {
        formatdoc! {r#"
            function first() -> Int {{ 1 }}

            function helper(value: Int) -> Int {{ {body} }}

            function main() -> Int {{ helper(value: first()) }}
        "#}
    };
    let file = session.set_file_text(path.clone(), text("value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let _ = session.snapshot().analysis(package).unwrap();
    let first = executed(&session, &log);
    assert!(first.iter().filter(|name| *name == "infer_body").count() > 3);

    session.set_file_text(
        path,
        text(indoc! {r#"
        let copied: Int = value;
            copied"#})
        .into(),
    );
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.diagnostics(package, file).unwrap(),
        Some(Vec::new())
    );
    assert_executions(
        &executed(&session, &log),
        &[
            ("function_body", 1),
            ("infer_body", 1),
            ("file_diagnostics", 1),
            ("package_scope", 0),
        ],
    );
}

#[test]
fn the_bundled_type_index_is_built_once() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = |parameter: &str| {
        formatdoc! {r#"
            function helper({parameter}: Int) -> Int {{ {parameter} }}
        "#}
    };
    let file = session.set_file_text(path.clone(), text("value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let count = |session: &Session| {
        executed(session, &log)
            .iter()
            .filter(|name| *name == "core_types")
            .count()
    };
    let _ = session.snapshot().analysis(package).unwrap();
    assert_eq!(count(&session), 1);
    // A new signature recomputes the package scope but not the bundled index.
    session.set_file_text(path, text("other").into());
    let _ = session.snapshot().analysis(package).unwrap();
    assert_eq!(count(&session), 0);
}

#[test]
fn editing_a_body_rebuilds_only_that_files_model() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let edited_path = VfsPath::in_memory("/memory/edited.nv");
    let text = |body: &str| {
        formatdoc! {r#"
            function edited() -> Int {{ {body} }}
        "#}
    };
    let edited = session.set_file_text(edited_path.clone(), text("1").into());
    let other = session.set_file_text(
        VfsPath::in_memory("/memory/other.nv"),
        "function other() -> Int { 2 }\n".into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![edited, other],
    );
    let _ = session.snapshot().analysis(package).unwrap();
    let _ = executed(&session, &log);

    session.set_file_text(edited_path, text("3").into());
    let _ = session.snapshot().analysis(package).unwrap();
    let ran = executed(&session, &log);
    let count = |name: &str| ran.iter().filter(|query| *query == name).count();
    assert_eq!(count("file_model"), 1, "{ran:?}");
    assert_eq!(count("infer_body"), 1, "{ran:?}");
    assert_eq!(count("package_scope"), 0, "{ran:?}");
}

#[test]
fn a_signature_edit_reexecutes_only_the_callee_and_its_three_callers() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function seed() -> Int { 1 }
        function first() -> Int { seed() }
        function second() -> Int { seed() }
        function third() -> Int { seed() }
        function unrelated() -> Int { 2 }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let check = |session: &Session| {
        assert_eq!(
            session.snapshot().diagnostics(package, file).unwrap(),
            Some(Vec::new())
        );
    };
    check(&session);
    executed(&session, &log);

    let offset = text.find("seed()").unwrap() + "seed(".len();
    assert_eq!(
        session.edit_file(&path, offset..offset, "extra: Int = 1"),
        Some(file)
    );
    check(&session);
    assert_executions(
        &executed(&session, &log),
        &[
            ("function_body", 1),
            ("infer_body", 4),
            ("file_diagnostics", 1),
        ],
    );
}

#[test]
fn a_same_length_body_edit_reuses_the_file_item_tree() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function first() -> Int { 1 }
        function second() -> Int { first() }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let check = |session: &Session| {
        assert_eq!(
            session.snapshot().diagnostics(package, file).unwrap(),
            Some(Vec::new())
        );
    };
    check(&session);
    executed(&session, &log);

    let offset = text.find('1').unwrap();
    assert_eq!(
        session.edit_file(&path, offset..offset + 1, "7"),
        Some(file)
    );
    check(&session);
    assert_executions(
        &executed(&session, &log),
        &[("item_ast", 1), ("item_tree", 0), ("infer_body", 1)],
    );
}

#[test]
fn adding_a_missing_callable_rechecks_the_caller() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function caller() -> Int { missing() }
        function unrelated() -> Int { 2 }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let diagnostics = |session: &Session| {
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
    };
    assert_eq!(diagnostics(&session).len(), 1);
    executed(&session, &log);

    assert_eq!(
        session.edit_file(
            &path,
            text.len()..text.len(),
            "function missing() -> Int { 1 }\n"
        ),
        Some(file),
    );
    assert!(diagnostics(&session).is_empty());
    assert_executions(&executed(&session, &log), &[("infer_body", 2)]);
}

#[test]
fn appending_an_unrelated_function_only_checks_its_body() {
    use salsa::{Database as _, plumbing::AsId};

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        #[meta::targets([.Statement])]
        attribute reason(_ text: String);
        pub const INITIAL: String = "initial";

        function first() -> Int {
            #[reason(INITIAL)]
            let total = add(1, 2);
            total
        }
        function second() -> Int { add(first(), 3) }
    "#};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let check = |session: &Session| {
        assert!(
            session
                .snapshot()
                .diagnostics(package, file)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    };
    check(&session);
    executed(&session, &log);

    assert_eq!(
        session.edit_file(
            &path,
            text.len()..text.len(),
            "function added() -> Int { 1 }\n"
        ),
        Some(file),
    );
    check(&session);
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let added = nieve_analysis::db::package_functions(db, package)
        .iter()
        .copied()
        .find(|id| id.key(db).name == "added")
        .unwrap();
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key }
                if db.ingredient_debug_name(database_key.ingredient_index()) == "infer_body" =>
            {
                Some(database_key.key_index())
            }
            _ => None,
        })
        .collect();
    assert_eq!(ran, [added.as_id()]);
}

#[test]
fn prepending_an_unrelated_function_only_checks_its_body() {
    use salsa::{Database as _, plumbing::AsId};

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function first() -> Int { add(1, 2) }
        function second() -> Int { add(first(), 3) }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let check = |session: &Session| {
        assert!(
            session
                .snapshot()
                .diagnostics(package, file)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    };
    check(&session);
    executed(&session, &log);

    assert_eq!(
        session.edit_file(&path, 0..0, "function added() -> Int { 1 }\n\n"),
        Some(file),
    );
    check(&session);
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let added = nieve_analysis::db::package_functions(db, package)
        .iter()
        .copied()
        .find(|id| id.key(db).name == "added")
        .unwrap();
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key }
                if db.ingredient_debug_name(database_key.ingredient_index()) == "infer_body" =>
            {
                Some(database_key.key_index())
            }
            _ => None,
        })
        .collect();
    assert_eq!(ran, [added.as_id()]);
}

#[test]
fn prepending_in_a_large_file_only_checks_the_new_body() {
    use salsa::{Database as _, plumbing::AsId};

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let mut text = String::new();
    for function in 1..=50 {
        text.push_str(&format!(
            "pub function f{function}(input: Int) -> Int {{\n    let local = add(input, 1);\n    add(local, 0)\n}}\n\n"
        ));
    }
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let check = |session: &Session| {
        assert!(
            session
                .snapshot()
                .diagnostics(package, file)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    };
    check(&session);
    executed(&session, &log);

    assert_eq!(
        session.edit_file(&path, 0..0, "function added() -> Int { 1 }\n\n"),
        Some(file),
    );
    check(&session);
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let added = nieve_analysis::db::package_functions(db, package)
        .iter()
        .copied()
        .find(|id| id.key(db).name == "added")
        .unwrap();
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key }
                if db.ingredient_debug_name(database_key.ingredient_index()) == "infer_body" =>
            {
                Some(database_key.key_index())
            }
            _ => None,
        })
        .collect();
    assert_eq!(ran, [added.as_id()], "ran {ran:?}");
}

#[test]
fn prepending_shifts_unchanged_reference_offsets() {
    use super::FilePosition;

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function first() -> Int { 1 }
        function second() -> Int { first() }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let call_offset = text.rfind("first()").unwrap();
    let references = |session: &Session, offset: usize| {
        session
            .snapshot()
            .references(
                FilePosition {
                    package,
                    file,
                    offset,
                },
                false,
            )
            .unwrap()
    };
    let before = references(&session, call_offset);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].span.start, call_offset);
    executed(&session, &log);

    let insert = "function added() -> Int { 2 }\n\n";
    assert_eq!(session.edit_file(&path, 0..0, insert), Some(file));
    assert!(
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
            .is_empty()
    );
    let shifted = call_offset + insert.len();
    let after = references(&session, shifted);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].span.start, shifted);
    let ran = executed(&session, &log);
    assert_eq!(ran.iter().filter(|query| *query == "infer_body").count(), 1);
}

#[test]
fn prepending_shifts_unchanged_body_diagnostic_offsets() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        function bad() -> Int { true }
        function good() -> Int { 1 }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let bad_offset = text.find("true").unwrap();
    let diagnostics = |session: &Session| {
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
    };
    let before = diagnostics(&session)
        .into_iter()
        .find(|item| item.code == "nv::semantic::return_type")
        .expect("return type diagnostic");
    assert_eq!(before.span.start, bad_offset);
    executed(&session, &log);

    let insert = "function added() -> Int { 2 }\n\n";
    assert_eq!(session.edit_file(&path, 0..0, insert), Some(file));
    let after = diagnostics(&session)
        .into_iter()
        .find(|item| item.code == "nv::semantic::return_type")
        .expect("return type diagnostic");
    assert_eq!(after.span.start, bad_offset + insert.len());
    assert_executions(&executed(&session, &log), &[("infer_body", 1)]);
}

#[test]
fn an_unrelated_record_keeps_field_access_cached() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {"
        struct Point { x: Int }
        function read(point: Point) -> Int {
            let copy: Point = point;
            copy.x
        }
        function unrelated() -> Int { 1 }
    "};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let diagnostics = |session: &Session| {
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
    };
    assert!(diagnostics(&session).is_empty());
    executed(&session, &log);

    assert_eq!(
        session.edit_file(
            &path,
            text.len()..text.len(),
            "struct Unused { value: Int }\n"
        ),
        Some(file),
    );
    assert!(diagnostics(&session).is_empty());
    assert_executions(&executed(&session, &log), &[("infer_body", 0)]);

    let type_offset = text.find("x: Int").unwrap() + "x: ".len();
    assert_eq!(
        session.edit_file(&path, type_offset..type_offset + 3, "Bool"),
        Some(file)
    );
    assert_eq!(diagnostics(&session)[0].code, "nv::semantic::return_type");
    assert_executions(&executed(&session, &log), &[("infer_body", 1)]);
}

#[test]
fn an_unrelated_impl_does_not_rerun_bodies_that_never_use_that_type() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        struct Used {
            value: Int,
        }

        function main() -> Int {
            Used(value: 1).value
        }
    "#};
    let file = session.set_file_text(path.clone(), text.into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let diagnostics = |session: &Session| {
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
    };
    assert!(diagnostics(&session).is_empty());
    executed(&session, &log);

    assert_eq!(
        session.edit_file(
            &path,
            text.len()..text.len(),
            indoc! {r#"
                struct Unused {
                    value: Int,
                }

                impl Unused {
                    function extra(self) -> Int {
                        self.value
                    }
                }
            "#},
        ),
        Some(file),
    );
    assert!(diagnostics(&session).is_empty());
    // The new method body is inferred once; `main` does not re-run.
    assert_executions(&executed(&session, &log), &[("infer_body", 1)]);
}
