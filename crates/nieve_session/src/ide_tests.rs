//! Editor queries on a snapshot.

use super::{FilePosition, Session};
use indoc::{formatdoc, indoc};

#[test]
fn definitions_in_bundled_modules_name_their_source() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        fn main() -> Int {
            add(1, 2)
        }
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let offset = text.find("add").unwrap();
    let location = snapshot
        .definition(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("add resolves");
    assert_ne!(location.file, file);
    let source = snapshot
        .bundled_source(location.file)
        .expect("defined in a bundled module");
    assert_eq!(source.text, &*snapshot.text(location.file));
    assert!(source.text[location.span.clone()].contains("add"));
    // The package analysis names the same module for the same input.
    let inputs = &nieve_analysis::db::package_inputs(&snapshot.db, package).files;
    let index = inputs
        .iter()
        .position(|&input| input == location.file)
        .unwrap();
    let analyzed = snapshot
        .analysis(package)
        .unwrap()
        .bundled_source(nieve_analysis::FileId::new(index))
        .expect("bundled inputs are named on the query path");
    assert_eq!(analyzed.module, source.module);
    assert!(snapshot.bundled_source(file).is_none());
}

#[test]
fn hover_shows_a_function_value_type() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        fn despawn(_ id: Int) -> Int {
            id
        }

        fn stored(_ id: Int) -> Int {
            let action: fn(_ id: Int) -> Int = despawn;
            action(id)
        }
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let offset = text.find("action:").unwrap();
    let (_, symbol) = snapshot
        .symbol_at(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("action resolves");
    assert!(
        symbol.signature.contains("fn(_ id: Int) -> Int"),
        "{}",
        symbol.signature
    );
}

#[test]
fn hover_shows_an_attribute_variant_shorthand() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        #[diagnostic::level(.Error)]
        pub diagnostic sample;
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let offset = text.find(".Error").unwrap() + 1;
    let (defined, symbol) = snapshot
        .symbol_at(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("shorthand resolves");
    let bundled = snapshot
        .bundled_source(defined)
        .expect("variant is defined in the bundled package");
    assert_eq!(symbol.signature, "Level::Error");
    assert_eq!(&bundled.text[symbol.definition], "Error");
    assert!(
        symbol.documentation.as_deref().is_some_and(
            |documentation| documentation.contains("Lint attributes cannot change it.")
        ),
        "{:?}",
        symbol.documentation
    );
    assert!(
        !symbol
            .documentation
            .as_deref()
            .is_some_and(|documentation| documentation.contains("How a diagnostic is reported.")),
        "{:?}",
        symbol.documentation
    );
}

#[test]
fn hover_shows_a_derived_partial_application_type() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        fn multiply(_ x: Int, _ y: Int) -> Int { x }

        fn run() -> Int {
            let double = multiply($, 2);
            double(3)
        }
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let offset = text.find("double").unwrap();
    let (_, symbol) = snapshot
        .symbol_at(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("double resolves");
    assert!(
        symbol.signature.contains("fn(_ x: Int) -> Int"),
        "{}",
        symbol.signature
    );
    let hints = snapshot.binding_type_hints(package, file).unwrap();
    assert!(
        hints
            .iter()
            .any(|(_, ty)| ty.contains("fn(_ x: Int) -> Int")),
        "{hints:?}"
    );
}

/// Editing one body of a 50-file package re-runs a bounded number of queries before the next
/// hover and diagnostics, however many files the package has.
#[test]
fn a_body_edit_in_a_large_package_re_runs_few_queries() {
    use std::sync::{Arc, Mutex};

    use nieve_base::VfsPath;
    use salsa::EventKind;

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(super::StdVfs), log.clone());
    let module = |index: usize, body: &str| {
        formatdoc! {r#"
            pub fn first_{index}(value: Int) -> Int {{ {body} }}

            pub fn second_{index}(value: Int) -> Int {{ first_{index}(value: value) }}

            fn third_{index}() -> Int {{ second_{index}(value: {index}) }}
        "#}
    };
    let manifest = session.set_file_text(
        VfsPath::in_memory("/memory/big/package.nv"),
        "// A package.\n".into(),
    );
    let path = |index: usize| VfsPath::in_memory(format!("/memory/big/src/m{index:02}.nv"));
    let files: Vec<_> = (0..50)
        .map(|index| session.set_file_text(path(index), module(index, "value").into()))
        .collect();
    let package = session.set_package(
        VfsPath::in_memory("/memory/big"),
        super::PackageKind::User,
        Some(manifest),
        files.clone(),
    );
    let edited = files[25];
    let query = |session: &Session| {
        let snapshot = session.snapshot();
        let diagnostics = snapshot.diagnostics(package, edited).unwrap().unwrap();
        let text = snapshot.text(edited);
        let offset = text.find("first_25(value: value)").unwrap();
        let symbol = snapshot
            .symbol_at(FilePosition {
                package,
                file: edited,
                offset,
            })
            .unwrap();
        (diagnostics, symbol.map(|(_, symbol)| symbol.signature))
    };
    let (diagnostics, symbol) = query(&session);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(symbol.is_some());
    log.lock().unwrap().clear();

    session.set_file_text(
        path(25),
        module(
            25,
            indoc! {r#"
            let other: Int = value;
                other"#},
        )
        .into(),
    );
    let (diagnostics, symbol) = query(&session);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(symbol.is_some());
    let ran: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index()).into_owned()
        })
        .collect();
    eprintln!("{} queries re-ran: {ran:?}", ran.len());
    assert_eq!(
        ran.iter().filter(|query| *query == "infer_body").count(),
        1,
        "{ran:?}"
    );
    assert_eq!(
        ran.iter().filter(|query| *query == "file_model").count(),
        1,
        "{ran:?}"
    );
    assert!(
        !ran.iter().any(|query| query == "package_analysis"),
        "{ran:?}"
    );
    assert!(!ran.contains(&"package_scope".to_owned()), "{ran:?}");
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "body_file_diagnostics")
            .count(),
        3,
        "{ran:?}"
    );
    assert_eq!(
        ran.iter()
            .filter(|query| *query == "body_projected_model")
            .count(),
        3,
        "{ran:?}"
    );
    assert!(ran.len() < 28, "{} queries re-ran: {ran:?}", ran.len());
}

#[test]
fn methods_support_hover_completion_and_signature_help() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        struct User {
            name: String,
        }

        impl User {
            fn display_name(self) -> String {
                self.name
            }
        }

        fn show(_ user: User) -> String {
            user.display_name()
        }
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let at = |offset| FilePosition {
        package,
        file,
        offset,
    };
    let method = text.find("user.display_name()").unwrap() + "user.".len();
    let (_, symbol) = snapshot
        .symbol_at(at(method))
        .unwrap()
        .expect("method hover");
    assert!(
        symbol.signature.contains("display_name"),
        "{}",
        symbol.signature
    );

    let dot = text.find("user.display_name()").unwrap() + "user.".len();
    let names: Vec<_> = snapshot
        .completions(at(dot))
        .unwrap()
        .into_iter()
        .map(|item| item.name.into_owned())
        .collect();
    assert!(names.contains(&"display_name".to_owned()), "{names:?}");
    assert!(names.contains(&"name".to_owned()), "{names:?}");

    let args = text.find("user.display_name()").unwrap() + "user.display_name(".len();
    let help = snapshot
        .call_signature(at(args))
        .unwrap()
        .expect("method signature help");
    assert!(
        help.signatures
            .iter()
            .any(|signature| signature.label.contains("display_name")),
        "{}",
        help.signatures
            .iter()
            .map(|signature| signature.label.as_ref())
            .collect::<Vec<_>>()
            .join("; ")
    );
}

#[test]
fn trailing_lambda_signature_help_uses_the_last_parameter() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        fn apply(_ action: fn(_ value: Int) -> Int) -> Int {
            action(1)
        }
        fn main() -> Int {
            apply { $0 }
        }
    "#};
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    let snapshot = session.snapshot();
    let offset = text.find("$0").unwrap();
    let help = snapshot
        .call_signature(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("trailing lambda signature help");
    assert_eq!(help.active_parameter, Some(0));
    assert!(
        help.signatures
            .iter()
            .any(|signature| signature.label.contains("apply")),
        "{}",
        help.signatures
            .iter()
            .map(|signature| signature.label.as_ref())
            .collect::<Vec<_>>()
            .join("; ")
    );
}
