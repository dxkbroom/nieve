//! Diagnostics as queries: policy and reuse.

use std::sync::{Arc, Mutex};

use indoc::{formatdoc, indoc};
use nieve_analysis::{
    FileId,
    db::{Db, file_diagnostics, package_diagnostics},
};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, StdVfs};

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
    let package = detached(&mut session, &path, "fn main() -> Int { missing }\n");
    let file = session.file(&path).unwrap();
    let codes = |session: &Session| -> Vec<&'static str> {
        let snapshot = session.snapshot();
        file_diagnostics(&snapshot.db, package, file)
            .as_ref()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    };
    assert_eq!(codes(&session), ["nv::semantic::unknown_name"]);
    session.set_file_text(
        path,
        indoc! {r#"
            fn main() -> Int { missing }
            fn (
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
            fn broken() -> Int {{ missing }}

            fn fine() -> Int {{ {body} }}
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

    // An edit after the error changes no diagnostic: the file's diagnostics are recomputed and
    // compare equal, so neither the package's list nor its reader runs again.
    session.set_file_text(
        path.clone(),
        text(indoc! {r#"
        let one: Int = 1;
            one"#})
        .into(),
    );
    assert_eq!(error_count(&session.snapshot().db, package), 1);
    let ran = executed(&session);
    assert!(ran.contains(&"file_diagnostics".to_owned()), "{ran:?}");
    assert!(!ran.contains(&"package_diagnostics".to_owned()), "{ran:?}");
    assert!(!ran.contains(&"error_count".to_owned()), "{ran:?}");

    // A new error does reach the reader.
    session.set_file_text(path, text("also_missing").into());
    assert_eq!(error_count(&session.snapshot().db, package), 2);
    assert!(executed(&session).contains(&"error_count".to_owned()));
}

const NEVER_ERRORS: &str = indoc! {r#"
    struct Failure { code: Int }

"#};

fn never_package(session: &mut Session, text: &str) -> PackageData {
    let path = VfsPath::in_memory("/memory/main.nv");
    detached(session, &path, &format!("{NEVER_ERRORS}{text}"))
}

fn never_codes(session: &Session, package: PackageData) -> Vec<(&'static str, String)> {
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

fn never_inferred(session: &Session, package: PackageData) -> Vec<String> {
    let snapshot = session.snapshot();
    let analysis = snapshot.analysis(package).unwrap();
    analysis
        .inferred_throws(FileId::new(0))
        .iter()
        .map(|throws| throws.label.clone())
        .collect()
}

#[test]
fn never_inhabits_if_tails_arguments_and_bindings() {
    let mut session = Session::new();
    let if_tail = never_package(
        &mut session,
        indoc! {r#"
            fn parse(_ value: Int) -> Int {
                if less_than(value, 0) {
                    throw(Failure(code: value))
                } else {
                    value
                }
            }
        "#},
    );
    assert_eq!(never_codes(&session, if_tail), Vec::new());
    assert_eq!(never_inferred(&session, if_tail), ["throws Failure"]);

    let mut session = Session::new();
    let argument = never_package(
        &mut session,
        indoc! {r#"
            fn id(_ value: Int) -> Int { value }
            fn fail() -> Int { id(throw(Failure(code: 1))) }
        "#},
    );
    assert_eq!(never_codes(&session, argument), Vec::new());
    assert_eq!(never_inferred(&session, argument), ["throws Failure"]);

    let mut session = Session::new();
    let binding = never_package(
        &mut session,
        indoc! {r#"
            fn fail() -> Int {
                let value: Int = throw(Failure(code: 1));
            }
        "#},
    );
    assert_eq!(never_codes(&session, binding), Vec::new());
    assert_eq!(never_inferred(&session, binding), ["throws Failure"]);
}

#[test]
fn throw_on_a_path_still_makes_later_code_unreachable() {
    let mut session = Session::new();
    let package = never_package(
        &mut session,
        indoc! {r#"
            fn fail() -> Int {
                let value: Int = throw(Failure(code: 1));
                value
            }
        "#},
    );
    assert_eq!(
        never_codes(&session, package),
        [(
            "nv::semantic::unreachable_code",
            "this code is unreachable".to_owned()
        )]
    );
    assert_eq!(never_inferred(&session, package), ["throws Failure"]);
}

#[test]
fn throws_never_still_rejects_a_throwing_body() {
    let mut session = Session::new();
    let package = never_package(
        &mut session,
        indoc! {r#"
            fn fail() -> Int throws Never { throw(Failure(code: 1)) }
        "#},
    );
    assert_eq!(
        never_codes(&session, package),
        [(
            "nv::semantic::escaping_error",
            "this expression throws `Failure`, but the declaration allows `Never`".to_owned()
        )]
    );
    assert!(never_inferred(&session, package).is_empty());
}

#[test]
fn defaults_still_cannot_throw() {
    let mut session = Session::new();
    let package = never_package(
        &mut session,
        indoc! {r#"
            fn boom() -> Int { throw(Failure(code: 1)) }
            fn retry(count: Int = boom()) -> Int { count }
        "#},
    );
    assert_eq!(
        never_codes(&session, package),
        [(
            "nv::semantic::escaping_error",
            "default or constant expressions cannot throw `Failure`".to_owned()
        )]
    );
}

#[test]
fn user_type_aliases_and_throws_unions_are_accepted() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            struct NetworkError {}
            struct Timeout {}

            type Errors = NetworkError | Timeout;

            fn parse(_ value: Int) -> Int throws Errors {
                throw(NetworkError())
            }

            fn identity(_ action: fn(_ id: Int) -> Int) -> Int {
                1
            }
        "#},
    );
    let snapshot = session.snapshot();
    let file = session.file(&path).unwrap();
    let diagnostics = file_diagnostics(&snapshot.db, package, file)
        .as_ref()
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

fn file_codes(session: &Session, package: PackageData) -> Vec<(&'static str, String)> {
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
fn function_values_can_be_passed_stored_and_called() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn despawn(_ id: Int) -> Int {
                id
            }

            fn apply(
                _ action: fn(_ id: Int) -> Int,
                _ id: Int
            ) -> Int {
                action(id)
            }

            fn after_despawn() -> Int {
                apply(despawn, 7)
            }

            fn stored(_ id: Int) -> Int {
                let action: fn(_ id: Int) -> Int = despawn;
                action(id)
            }
        "#},
    );
    let snapshot = session.snapshot();
    let file = session.file(&path).unwrap();
    let diagnostics = file_diagnostics(&snapshot.db, package, file)
        .as_ref()
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn greet_does_not_inhabit_shout() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn greet(to name: String) -> String {
                name
            }

            fn shout(_ text: String) -> String {
                text
            }

            fn apply(_ action: fn(to name: String) -> String) -> String {
                action(to: "hi")
            }

            fn run() -> String {
                apply(shout)
            }
        "#},
    );
    let codes = file_codes(&session, package);
    assert_eq!(
        codes,
        [(
            "nv::semantic::argument_type",
            "expected `fn(to name: String) -> String`, found `fn(_ text: String) -> String`"
                .to_owned()
        )]
    );
}

#[test]
fn a_throwing_function_does_not_inhabit_an_infallible_function_type() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            struct WorldError {}

            fn despawn(_ id: Int) -> Int throws WorldError {
                id
            }

            fn apply(
                _ action: fn(_ id: Int) -> Int,
                _ id: Int
            ) -> Int {
                action(id)
            }

            fn after_despawn() -> Int {
                apply(despawn, 7)
            }
        "#},
    );
    let codes = file_codes(&session, package);
    assert_eq!(
        codes,
        [(
            "nv::semantic::escaping_error",
            "this function throws `WorldError`, but the expected type allows no errors".to_owned()
        )]
    );
}

#[test]
fn an_expected_function_type_selects_one_overload() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn combine(_ x: Int) -> Int {
                x
            }

            fn combine(_ x: Int, _ y: Int) -> Int {
                y
            }

            fn apply(_ action: fn(_ x: Int) -> Int) -> Int {
                action(1)
            }

            fn run() -> Int {
                apply(combine)
            }
        "#},
    );
    let snapshot = session.snapshot();
    let file = session.file(&path).unwrap();
    let diagnostics = file_diagnostics(&snapshot.db, package, file)
        .as_ref()
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn an_ambiguous_function_value_is_an_error() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn combine(_ x: Int) -> Int {
                x
            }

            fn combine(_ x: Int, _ y: Int) -> Int {
                y
            }

            fn run() -> Int {
                let action = combine;
                1
            }
        "#},
    );
    assert_eq!(
        file_codes(&session, package),
        [(
            "nv::semantic::ambiguous_call",
            "`combine` is ambiguous between 2 overloads".to_owned()
        )]
    );
}

#[test]
fn a_mismatched_overload_is_an_error() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn combine(_ x: Int, _ y: Int) -> Int {
                y
            }

            fn combine(_ x: Int, _ y: Int, _ z: Int) -> Int {
                z
            }

            fn apply(_ action: fn(_ x: Int) -> Int) -> Int {
                action(1)
            }

            fn run() -> Int {
                apply(combine)
            }
        "#},
    );
    let codes = file_codes(&session, package);
    assert!(
        codes.iter().any(|(code, message)| {
            *code == "nv::semantic::no_match"
                && message.contains("no overload of `combine` matches the expected function type")
        }),
        "{codes:?}"
    );
}

#[test]
fn map_selects_trim_from_the_expected_function_type() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn trim(_ text: String) -> String {
                text
            }

            fn trim(_ text: String, _ extra: String) -> String {
                extra
            }

            fn map(
                _ names: List<String>,
                _ action: fn(_ text: String) -> String
            ) -> List<String> {
                names
            }

            fn run() -> List<String> {
                map(["a"], trim)
            }
        "#},
    );
    let snapshot = session.snapshot();
    let file = session.file(&path).unwrap();
    let diagnostics = file_diagnostics(&snapshot.db, package, file)
        .as_ref()
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn constant_initializers_report_suspension() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
            fn pause() -> Unit effects suspend { () }

            const PAUSE = pause();
        "#},
    );
    let snapshot = session.snapshot();
    let file = session.file(&path).unwrap();
    let diagnostics = file_diagnostics(&snapshot.db, package, file)
        .as_ref()
        .unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "nv::semantic::suspend_not_allowed"),
        "{diagnostics:?}",
    );
}

#[test]
fn diagnostic_expectations_are_scoped_and_rechecked_on_edit() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = indoc! {r#"
        fn main() -> Unit {
            #[diagnostic::expect(nv::semantic::unknown_function)]
            missing();
            other();
        }
    "#};
    let package = detached(&mut session, &path, source);
    let file = session.file(&path).unwrap();
    let report = |session: &Session| {
        session
            .snapshot()
            .diagnostic_report(package, file)
            .unwrap()
            .unwrap()
    };
    let first = report(&session);
    assert_eq!(first.expected.len(), 1);
    assert_eq!(&source[first.expected[0].span.clone()], "missing");
    assert_eq!(first.reported.len(), 1);
    assert_eq!(&source[first.reported[0].span.clone()], "other");
    session.set_file_text(path, source.replace("missing();", "let value = 1;").into());
    let second = report(&session);
    assert!(second.expected.is_empty());
    assert_eq!(
        second.reported.iter().map(|d| d.code).collect::<Vec<_>>(),
        [
            "nv::annotation::unmet_expectation",
            "nv::semantic::unknown_function"
        ]
    );
}

#[test]
fn diagnostic_expectations_consume_one_occurrence_and_preserve_other_codes() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let package = detached(
        &mut session,
        &path,
        indoc! {r#"
        #[diagnostic::expect(nv::semantic::unknown_function)]
        fn main() -> Int {
            missing();
            other();
            no_value
        }
    "#},
    );
    let file = session.file(&path).unwrap();
    let report = session
        .snapshot()
        .diagnostic_report(package, file)
        .unwrap()
        .unwrap();
    assert_eq!(report.expected.len(), 1);
    assert_eq!(
        report.reported.iter().map(|d| d.code).collect::<Vec<_>>(),
        [
            "nv::semantic::unknown_function",
            "nv::semantic::unknown_name"
        ]
    );
}

#[test]
fn diagnostic_expectations_match_inner_scopes_first_and_respect_lint_levels() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = indoc! {r#"
        #[diagnostic::expect(nv::semantic::unknown_function)]
        fn main() -> Unit {
            #[diagnostic::expect(nv::semantic::unknown_function)]
            missing();
        }

        #[diagnostic::expect(nv::semantic::constant_name)]
        const value = 1;

        #[diagnostic::expect(nv::semantic::constant_name)]
        #[lint::allow(nv::semantic::constant_name, reason: #:md("A legacy spelling."))]
        const other = 2;
    "#};
    let package = detached(&mut session, &path, source);
    let file = session.file(&path).unwrap();
    let snapshot = session.snapshot();
    let report = snapshot.diagnostic_report(package, file).unwrap().unwrap();
    assert_eq!(report.expected.len(), 2);
    assert!(report.expected[1].is_warning());
    assert_eq!(report.reported.len(), 2);
    assert_eq!(report.reported[0].span.start, 0);
    assert_eq!(
        report.reported[1].span.start,
        source.rfind("#[diagnostic").unwrap()
    );
    assert!(
        report
            .reported
            .iter()
            .all(|d| d.code == "nv::annotation::unmet_expectation")
    );
}
