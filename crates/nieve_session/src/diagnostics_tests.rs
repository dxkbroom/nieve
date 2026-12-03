//! Diagnostics as queries: agreement with the one-pass analyzer, policy, and reuse.

use std::sync::{Arc, Mutex};

use indoc::{formatdoc, indoc};
use nieve_analysis::{
    FileId,
    db::{Db, file_diagnostics, legacy_package_analysis, package_diagnostics},
};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, StdVfs, scope_tests::corpus};

#[test]
fn package_diagnostics_match_the_one_pass_analyzer() {
    let mut session = Session::new();
    let units = corpus(&mut session);
    let snapshot = session.snapshot();
    let (mut files, mut diagnostics) = (0, 0);
    for &unit in &units {
        let legacy = legacy_package_analysis(&snapshot.db, unit);
        for (index, entry) in package_diagnostics(&snapshot.db, unit).iter().enumerate() {
            assert_eq!(
                entry.diagnostics,
                legacy.diagnostics(FileId::new(index)),
                "{:?}",
                snapshot.path(entry.file)
            );
            files += 1;
            diagnostics += entry.diagnostics.len();
        }
    }
    println!(
        "{} units, {files} files, {diagnostics} diagnostics compared",
        units.len()
    );
    assert!(files >= 308 && diagnostics > 0);
}

fn detached(session: &mut Session, path: &VfsPath, text: &str) -> PackageData {
    let file = session.set_file_text(path.clone(), text.into());
    session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    )
}

#[test]
fn syntax_errors_are_reported_with_semantic_diagnostics() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(&mut session, &path, "function main() -> Int { missing }\n");
    let file = session.file(&path).unwrap();
    let codes = |session: &Session| -> Vec<&'static str> {
        let snapshot = session.snapshot();
        file_diagnostics(&snapshot.db, package, file)
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    };
    assert_eq!(codes(&session), ["nv::semantic::unknown_name"]);
    session.set_file_text(
        path,
        indoc! {r#"
            function main() -> Int { missing }
            function (
        "#}
        .into(),
    );
    let codes = codes(&session);
    assert_eq!(codes[0], "nv::semantic::unknown_name", "{codes:?}");
    assert!(codes.len() > 1, "{codes:?}");
    assert!(
        codes[1..]
            .iter()
            .all(|code| code.starts_with("nv::syntax::")),
        "{codes:?}"
    );
}

/// A query downstream of the diagnostics, standing in for an editor publishing them.
#[salsa::tracked(returns(copy))]
fn error_count(db: &dyn Db, package: PackageData) -> usize {
    package_diagnostics(db, package)
        .iter()
        .map(|entry| entry.diagnostics.len())
        .sum()
}

#[test]
fn unchanged_diagnostics_are_not_republished() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let text = |body: &str| {
        formatdoc! {r#"
            function broken() -> Int {{ missing }}

            function fine() -> Int {{ {body} }}
        "#}
    };
    let package = detached(&mut session, &path, &text("1"));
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
    assert_eq!(error_count(&session.snapshot().db, package), 1);
    let _ = executed(&session);

    // An edit after the error changes no diagnostic: they are recomputed and compare equal.
    session.set_file_text(
        path.clone(),
        text(indoc! {r#"
        let one: Int = 1;
            one"#})
        .into(),
    );
    assert_eq!(error_count(&session.snapshot().db, package), 1);
    let ran = executed(&session);
    assert!(ran.contains(&"package_diagnostics".to_owned()), "{ran:?}");
    assert!(!ran.contains(&"error_count".to_owned()), "{ran:?}");

    // A new error does reach the reader.
    session.set_file_text(path, text("also_missing").into());
    assert_eq!(error_count(&session.snapshot().db, package), 2);
    assert!(executed(&session).contains(&"error_count".to_owned()));
}
