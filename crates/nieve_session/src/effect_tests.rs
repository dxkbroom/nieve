//! What callables throw, through the `function_effects` query.

use std::sync::{Arc, Mutex};

use indoc::{formatdoc, indoc};
use nieve_analysis::FileId;
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, StdVfs};

const ERRORS: &str = indoc! {r#"
    struct Failure { code: Int }
    struct Other { code: Int }

"#};

fn package(session: &mut Session, text: &str) -> (PackageData, VfsPath) {
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(path.clone(), format!("{ERRORS}{text}").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    (package, path)
}

/// The inferred `throws` labels of the file, in source order.
fn inferred(session: &Session, package: PackageData) -> Vec<String> {
    let snapshot = session.snapshot();
    let analysis = snapshot.analysis(package).unwrap();
    analysis
        .inferred_throws(FileId::new(0))
        .iter()
        .map(|throws| throws.label.clone())
        .collect()
}

fn codes(session: &Session, package: PackageData) -> Vec<(&'static str, String)> {
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    snapshot
        .diagnostics(package, file)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|diagnostic| (diagnostic.code, diagnostic.message))
        .collect()
}

#[test]
fn mutual_recursion_without_annotations_converges() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function ping(n: Int) -> Int {
                if less_than(n, 0) { throw(Failure(code: n)); };
                pong(n: n)
            }

            function pong(n: Int) -> Int { ping(n: subtract(n, 1)) }

            function quiet(n: Int) -> Int { n }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(
        inferred(&session, package),
        ["throws Failure", "throws Failure"]
    );
}

#[test]
fn a_declared_throws_type_is_a_ceiling() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function fails() -> Int { throw(Failure(code: 1)) }

            function strict() -> Int throws Other { fails() }

            function caller() -> Int { strict() }
        "#},
    );
    assert_eq!(
        codes(&session, package),
        [(
            "nv::semantic::escaping_error",
            "this expression throws `Failure`, but the declaration allows `Other`".to_owned()
        )]
    );
    assert_eq!(
        inferred(&session, package),
        ["throws Failure", "throws Other"]
    );
}

#[test]
fn a_declared_throws_union_is_a_ceiling() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            type Errors = Failure | Other;

            function subset() -> Int throws Failure | Other {
                throw(Failure(code: 1))
            }

            function aliased() -> Int throws Errors {
                throw(Other(code: 2))
            }

            function both() -> Int throws Failure | Other {
                if true { throw(Failure(code: 1)) } else { throw(Other(code: 2)) }
            }

            function caller() -> Int { subset() }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(inferred(&session, package), ["throws Failure | Other"]);
}

#[test]
fn a_narrow_throws_union_rejects_an_error_outside_the_ceiling() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            struct Extra { code: Int }

            function narrow() -> Int throws Failure | Other {
                throw(Extra(code: 1))
            }
        "#},
    );
    assert_eq!(
        codes(&session, package),
        [(
            "nv::semantic::escaping_error",
            "this expression throws `Extra`, but the declaration allows `Failure | Other`"
                .to_owned()
        )]
    );
    assert!(inferred(&session, package).is_empty());
}

#[test]
fn omitting_throws_infers_a_union() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function mixed() -> Int {
                if true { throw(Failure(code: 1)) } else { throw(Other(code: 2)) }
            }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(inferred(&session, package), ["throws Failure | Other"]);
}

#[test]
fn editing_a_leaf_reruns_only_its_dependents() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let text = |leaf: &str| {
        formatdoc! {r#"
            function leaf() -> Int {{ {leaf} }}

            function middle() -> Int {{ leaf() }}

            function unrelated() -> Int {{ 2 }}
        "#}
    };
    let (package, path) = package(&mut session, &text("throw(Failure(code: 1))"));
    assert_eq!(
        inferred(&session, package),
        ["throws Failure", "throws Failure"]
    );
    let executed = |session: &Session| {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some(database_key),
                _ => None,
            })
            .filter(|key| {
                salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index())
                    == "function_effects"
            })
            .count()
    };
    assert!(executed(&session) > 3);

    session.set_file_text(path, format!("{ERRORS}{}", text("1")).into());
    assert_eq!(inferred(&session, package), Vec::<String>::new());
    // `leaf` changed and `middle` reads it; `unrelated` and every bundled callable are reused.
    assert_eq!(executed(&session), 2);
}

#[test]
fn self_recursion_throws_what_its_body_throws() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function countdown(n: Int) -> Int {
                if less_than(n, 0) { throw(Failure(code: n)); };
                countdown(n: subtract(n, 1))
            }

            function loop_forever(n: Int) -> Int { loop_forever(n: n) }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(inferred(&session, package), ["throws Failure"]);
}

#[test]
fn an_error_entering_a_long_cycle_reaches_every_member() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function first(n: Int) -> Int { second(n: n) }

            function second(n: Int) -> Int { third(n: n) }

            function third(n: Int) -> Int {
                if less_than(n, 0) { throw(Other(code: n)); };
                first(n: subtract(n, 1))
            }

            function outside() -> Int { second(n: 3) }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(
        inferred(&session, package),
        [
            "throws Other",
            "throws Other",
            "throws Other",
            "throws Other"
        ]
    );
}

#[test]
fn a_cycle_collects_the_errors_of_every_member() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function left(n: Int) -> Int {
                if less_than(n, 0) { throw(Failure(code: n)); };
                right(n: subtract(n, 1))
            }

            function right(n: Int) -> Int {
                if less_than(n, 5) { throw(Other(code: n)); };
                left(n: subtract(n, 1))
            }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    let labels = inferred(&session, package);
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0], labels[1]);
    assert!(
        labels[0].contains("Failure") && labels[0].contains("Other"),
        "{labels:?}"
    );
}

#[test]
fn generic_errors_are_substituted_through_a_cycle() {
    let mut session = Session::new();
    let (package, _) = package(
        &mut session,
        indoc! {r#"
            function fail<E>(error: E) -> Int { throw(error) }

            function retry(n: Int) -> Int {
                if less_than(n, 0) { fail(error: Failure(code: n)); };
                again(n: subtract(n, 1))
            }

            function again(n: Int) -> Int { retry(n: n) }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::new());
    assert_eq!(
        inferred(&session, package),
        ["throws E", "throws Failure", "throws Failure"]
    );
}

#[test]
fn removing_a_throw_only_rechecks_the_affected_files() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let manifest = session.set_file_text(
        VfsPath::in_memory("/app/package.nv"),
        "#![project::package(app)]\n".into(),
    );
    let leaf_path = VfsPath::in_memory("/app/src/leaf.nv");
    let leaf_body = "throw(Failure(code: 1))";
    let leaf = session.set_file_text(
        leaf_path.clone(),
        formatdoc! {"
            struct Failure {{ code: Int }}
            pub function leaf() -> Int {{ {leaf_body} }}
        "}
        .into(),
    );
    let caller = session.set_file_text(
        VfsPath::in_memory("/app/src/main.nv"),
        indoc! {"
            #![scope::import(leaf, members: [leaf])]
            function main() -> Int throws Never { leaf() }
        "}
        .into(),
    );
    let other = session.set_file_text(
        VfsPath::in_memory("/app/src/other.nv"),
        "function unrelated() -> Int { 0 }\n".into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/app"),
        PackageKind::User,
        Some(manifest),
        vec![leaf, caller, other],
    );
    let check = |session: &Session| {
        let snapshot = session.snapshot();
        [leaf, caller, other].map(|file| {
            snapshot
                .diagnostics(package, file)
                .unwrap()
                .unwrap()
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        check(&session),
        [vec![], vec!["nv::semantic::escaping_error"], vec![]]
    );
    super::scope_tests::executed(&session, &log);

    let offset = session.snapshot().text(leaf).find(leaf_body).unwrap();
    assert_eq!(
        session.edit_file(&leaf_path, offset..offset + leaf_body.len(), "1"),
        Some(leaf)
    );
    assert!(check(&session).iter().all(Vec::is_empty));
    let ran = super::scope_tests::executed(&session, &log);
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "file_diagnostics")
            .count(),
        2,
        "{ran:?}"
    );
    assert_eq!(
        ran.iter().filter(|query| *query == "infer_body").count(),
        1,
        "{ran:?}"
    );
    assert!(
        !ran.iter().any(|query| query == "initializer_delegations"),
        "{ran:?}"
    );
}
