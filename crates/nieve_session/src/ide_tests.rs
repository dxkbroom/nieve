//! Editor queries on a snapshot against the one-pass analyzer over the same inputs.

use indoc::{formatdoc, indoc};
use nieve_analysis::{FileId, db::legacy_package_analysis};

use super::{FilePosition, Session, scope_tests::corpus};

/// The start of every identifier, number and string, where editor requests usually land.
fn token_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len())
        .filter(|&index| {
            let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
            (word(bytes[index]) || bytes[index] == b'"' || bytes[index] == b'(')
                && (index == 0 || !word(bytes[index - 1]))
        })
        .collect()
}

#[test]
fn snapshot_queries_match_the_one_pass_analyzer() {
    let mut session = Session::new();
    let units = corpus(&mut session);
    let snapshot = session.snapshot();
    let db = &snapshot.db;
    let mut checked = 0;
    for &package in &units {
        let legacy = legacy_package_analysis(db, package);
        let inputs = &nieve_analysis::db::package_inputs(db, package).files;
        let sources: Vec<_> = inputs
            .iter()
            .map(|file| (snapshot.parse(*file), &**file.text(db)))
            .collect();
        for &file in snapshot.package_files(package) {
            let index = FileId::new(inputs.iter().position(|&input| input == file).unwrap());
            let text = snapshot.text(file);
            for offset in token_starts(&text) {
                let at = FilePosition {
                    package,
                    file,
                    offset,
                };
                let path = snapshot.path(file);
                let symbol = snapshot.symbol_at(at).unwrap();
                let expected = legacy.symbol_at(index, offset);
                assert_eq!(
                    symbol,
                    expected
                        .clone()
                        .map(|(file, symbol)| (inputs[file.index()], symbol)),
                    "{path:?}@{offset}"
                );
                let definition = snapshot.definition(at).unwrap();
                assert_eq!(
                    definition.map(|location| (location.file, location.span)),
                    expected.map(|(file, symbol)| (inputs[file.index()], symbol.definition)),
                    "{path:?}@{offset}"
                );
                let references: Vec<_> = snapshot
                    .references(at, true)
                    .unwrap()
                    .into_iter()
                    .map(|location| (location.file, location.span))
                    .collect();
                let expected: Vec<_> = legacy
                    .references_at(index, offset, true)
                    .into_iter()
                    .map(|(file, span)| (inputs[file.index()], span))
                    .collect();
                assert_eq!(references, expected, "{path:?}@{offset}");
                let help = |help: Option<nieve_analysis::CallSignatureHelp<'_>>| {
                    help.map(|help| {
                        (
                            help.active_parameter,
                            help.signatures
                                .into_iter()
                                .map(|signature| {
                                    (signature.label.into_owned(), signature.parameters.len())
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                };
                assert_eq!(
                    help(snapshot.call_signature(at).unwrap()),
                    help(legacy.call_signature(&sources, index, offset)),
                    "{path:?}@{offset}"
                );
                checked += 1;
            }
            assert_eq!(
                snapshot.inferred_throws(package, file).unwrap().len(),
                legacy.inferred_throws(index).len()
            );
            assert_eq!(
                snapshot.binding_type_hints(package, file).unwrap(),
                legacy.binding_type_hints(index).collect::<Vec<_>>()
            );
        }
    }
    eprintln!("compared {checked} positions");
    assert!(checked > 2000, "{checked}");
}

/// Completion, rename and import fixes read the package paths; compare them with the one-pass
/// analyzer over the same inputs and paths, for each example package on disk.
#[test]
fn layout_features_match_the_package_analyzer() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/packages")
        .canonicalize()
        .unwrap();
    let mut checked = 0;
    for name in ["basic", "cold_chain", "upload_client"] {
        let root = examples.join(name);
        let mut session = Session::new();
        let package = session.load_package(&root).unwrap();
        let snapshot = session.snapshot();
        let files = snapshot.package_inputs(package).unwrap();
        let paths: Vec<_> = files
            .iter()
            .map(|&file| snapshot.path(file).as_path().to_owned())
            .collect();
        let sources: Vec<_> = files
            .iter()
            .map(|&file| (snapshot.parse(file), snapshot.source_text(file)))
            .collect();
        let legacy = nieve_analysis::db::legacy_package_analysis(&snapshot.db, package);
        let path_of = |file: super::SourceFile| snapshot.path(file).as_path().to_owned();
        for (index, &file) in files.iter().enumerate() {
            if !snapshot.package_files(package).contains(&file) {
                continue;
            }
            let index = FileId::new(index);
            let text = snapshot.text(file);
            for offset in token_starts(&text).into_iter().chain([text.len()]) {
                let at = FilePosition {
                    package,
                    file,
                    offset,
                };
                let completions: Vec<_> = snapshot
                    .completions(at)
                    .unwrap()
                    .into_iter()
                    .map(|item| (item.name.into_owned(), item.signature.into_owned()))
                    .collect();
                let expected: Vec<_> = legacy
                    .completions(&sources, index, offset)
                    .into_iter()
                    .map(|item| (item.name.into_owned(), item.signature.into_owned()))
                    .collect();
                assert_eq!(completions, expected, "{name}/{index:?}@{offset}");
                let renamed = snapshot.rename(at, "renamed_name").unwrap().map(|spans| {
                    spans
                        .into_iter()
                        .map(|location| (path_of(location.file), location.span))
                        .collect::<Vec<_>>()
                });
                let expected = legacy
                    .rename_spans(&sources, index, offset, "renamed_name")
                    .map(|spans| {
                        spans
                            .into_iter()
                            .map(|(file, span)| (paths[file.index()].clone(), span))
                            .collect::<Vec<_>>()
                    });
                assert_eq!(renamed, expected, "{name}/{index:?}@{offset}");
                checked += 1;
            }
            let fixes = |fixes: Vec<nieve_analysis::ImportFix>| {
                fixes
                    .into_iter()
                    .map(|fix| (fix.module, fix.name, fix.offset, fix.insertion))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                fixes(snapshot.import_fixes(package, file, 0..text.len()).unwrap()),
                fixes(legacy.import_fixes(&sources, index, 0..text.len()))
            );
        }
    }
    eprintln!("compared {checked} positions");
    assert!(checked > 300, "{checked}");
}

#[test]
fn definitions_in_bundled_modules_name_their_source() {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let text = indoc! {r#"
        function main() -> Int {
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
        .bundled_source(FileId::new(index))
        .expect("bundled inputs are named on the query path");
    assert_eq!(analyzed.module, source.module);
    assert!(snapshot.bundled_source(file).is_none());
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
            pub function first_{index}(value: Int) -> Int {{ {body} }}

            pub function second_{index}(value: Int) -> Int {{ first_{index}(value: value) }}

            function third_{index}() -> Int {{ second_{index}(value: {index}) }}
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
    assert!(!ran.contains(&"package_scope".to_owned()), "{ran:?}");
    assert!(ran.len() < 20, "{} queries re-ran: {ran:?}", ran.len());
}
