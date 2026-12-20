//! Exercise editor queries over the examples and check their results directly.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use nieve_analysis::Code;

use super::{FilePosition, Location, PackageData, Session, Snapshot, SourceFile};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap()
}

fn source_files(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(source_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "nv") {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// The start of each word, string and argument list, where editor requests usually land.
fn token_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    (0..bytes.len()).filter(|&index| {
        let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
        (word(bytes[index]) || bytes[index] == b'"' || bytes[index] == b'(')
            && (index == 0 || !word(bytes[index - 1]))
    })
}

fn check_span(snapshot: &Snapshot, file: SourceFile, span: &Range<usize>, context: &str) {
    let text = snapshot.source_text(file);
    assert!(
        text.get(span.clone()).is_some(),
        "{context}: invalid span {span:?} in {} ({} bytes)",
        snapshot.path(file).as_path().display(),
        text.len(),
    );
}

fn check_location(snapshot: &Snapshot, location: &Location, context: &str) {
    check_span(snapshot, location.file, &location.span, context);
}

fn check_file(
    snapshot: &Snapshot,
    package: PackageData,
    file: SourceFile,
    with_layout: bool,
    queried: &mut HashSet<(SourceFile, Range<usize>)>,
) {
    let path = snapshot.path(file).as_path().display();
    let text = snapshot.source_text(file);
    let context = path.to_string();
    for diagnostic in snapshot.diagnostics(package, file).unwrap().unwrap() {
        assert!(
            Code::of(&diagnostic).is_some(),
            "{path}: unknown code {}",
            diagnostic.code
        );
        check_span(snapshot, file, &diagnostic.span, &context);
    }
    for throws in snapshot.inferred_throws(package, file).unwrap() {
        assert!(
            text.is_char_boundary(throws.offset) && !throws.label.is_empty(),
            "{path}: invalid throws hint"
        );
    }
    for (offset, hint) in snapshot.binding_type_hints(package, file).unwrap() {
        assert!(
            text.is_char_boundary(offset) && !hint.is_empty(),
            "{path}: invalid binding hint"
        );
    }
    for offset in token_starts(text).chain(std::iter::once(text.len())) {
        let at = FilePosition {
            package,
            file,
            offset,
        };
        let context = format!("{path}:{offset}");
        let symbol = snapshot.symbol_at(at).unwrap();
        let definition = snapshot.definition(at).unwrap();
        assert_eq!(
            definition,
            symbol.as_ref().map(|(target, symbol)| Location {
                file: *target,
                span: symbol.definition.clone(),
            }),
            "{context}: inconsistent definition"
        );
        if let Some((target, symbol)) = symbol {
            check_span(snapshot, target, &symbol.definition, &context);
            // A reference result describes the whole declaration's occurrence set. Exercise
            // it once per declaration and package rather than repeating large identical lists.
            if queried.insert((target, symbol.definition)) {
                for location in snapshot.references(at, true).unwrap() {
                    check_location(snapshot, &location, &context);
                }
                if with_layout && let Some(edits) = snapshot.rename(at, "renamed_name").unwrap() {
                    for location in edits {
                        check_location(snapshot, &location, &context);
                    }
                }
            }
        }
        if let Some(help) = snapshot.call_signature(at).unwrap() {
            assert!(
                !help.signatures.is_empty(),
                "{context}: empty signature help"
            );
            for signature in &help.signatures {
                assert!(
                    !signature.label.is_empty(),
                    "{context}: empty signature label"
                );
            }
            if let Some(active) = help.active_parameter {
                assert!(
                    help.signatures
                        .iter()
                        .any(|signature| active < signature.parameters.len()),
                    "{context}: active parameter {active} is outside all signatures"
                );
            }
        }
        if with_layout {
            for item in snapshot.completions(at).unwrap() {
                assert!(!item.name.is_empty(), "{context}: empty completion name");
                if let Some(edit) = item.edit {
                    check_span(snapshot, file, &edit.range, &context);
                }
            }
        }
    }
    if with_layout {
        for fix in snapshot.import_fixes(package, file, 0..text.len()).unwrap() {
            assert!(
                text.is_char_boundary(fix.offset) && !fix.insertion.is_empty(),
                "{path}: invalid import fix"
            );
        }
    }
}

#[test]
fn loose_examples_report_expected_diagnostics_and_support_editor_queries() {
    let examples = examples();
    let mut session = Session::new();
    for (directory, domain) in [
        ("syntax/valid", None),
        ("syntax/invalid", Some("syntax")),
        ("semantics/valid", None),
        ("semantics/invalid", Some("semantic")),
        ("semantics/annotations/invalid", Some("annotation")),
        ("semantics/contracts/invalid", Some("contract")),
        ("semantics/eval/invalid", Some("eval")),
    ] {
        let paths = source_files(&examples.join(directory));
        assert!(!paths.is_empty(), "{directory}: no examples");
        for path in paths {
            // Detached units are keyed by directory. Finish querying each file before loading
            // another file in the same directory, which updates that unit.
            let package = session
                .load_detached(path.parent().unwrap(), std::slice::from_ref(&path))
                .unwrap();
            let file = session.load_file(&path).unwrap();
            let snapshot = session.snapshot();
            assert_eq!(snapshot.package_files(package), &[file]);
            let diagnostics = snapshot.diagnostics(package, file).unwrap().unwrap();
            if let Some(domain) = domain {
                let stem = path.file_stem().unwrap().to_str().unwrap();
                let expected = format!("nv::{domain}::{stem}");
                assert!(
                    diagnostics
                        .iter()
                        .any(|diagnostic| diagnostic.code == expected),
                    "{}: expected {expected}, got {:?}",
                    path.display(),
                    diagnostics
                        .iter()
                        .map(|diagnostic| diagnostic.code)
                        .collect::<Vec<_>>()
                );
            } else {
                assert!(
                    diagnostics.is_empty(),
                    "{}: unexpected diagnostics {diagnostics:?}",
                    path.display()
                );
            }
            check_file(&snapshot, package, file, false, &mut HashSet::new());
        }
    }
}

#[test]
fn package_examples_and_core_support_editor_queries() {
    let examples = examples();
    let mut session = Session::new();
    let core = session.core();
    let mut units = vec![(core, false)];
    for name in ["basic", "cold_chain", "upload_client"] {
        let package = session
            .load_package(&examples.join("packages").join(name))
            .unwrap();
        units.push((package, true));
    }
    let workspace = session
        .load_workspace(&examples.join("workspaces/resize"))
        .unwrap();
    units.extend(
        workspace
            .members(&session.db)
            .iter()
            .map(|&package| (package, false)),
    );
    let modules = examples.join("modules/basic");
    let package = session
        .load_detached(&modules, &source_files(&modules))
        .unwrap();
    units.push((package, false));

    let snapshot = session.snapshot();
    for (package, with_layout) in units {
        let mut queried = HashSet::new();
        for &file in snapshot.package_files(package) {
            check_file(&snapshot, package, file, with_layout, &mut queried);
        }
    }
}

#[test]
fn imported_function_definition_references_and_rename_agree() {
    let mut session = Session::new();
    let root = examples().join("packages/basic");
    let package = session.load_package(&root).unwrap();
    let main = session.load_file(&root.join("src/main.nv")).unwrap();
    let ports = session
        .load_file(&root.join("src/network/ports.nv"))
        .unwrap();
    let snapshot = session.snapshot();
    let name = "https_port";
    let location = |file, start| Location {
        file,
        span: start..start + name.len(),
    };
    let import = location(main, snapshot.source_text(main).find(name).unwrap());
    let call = location(main, snapshot.source_text(main).rfind(name).unwrap());
    let declaration = location(ports, snapshot.source_text(ports).find(name).unwrap());
    let at = FilePosition {
        package,
        file: main,
        offset: call.span.start,
    };

    let (_, symbol) = snapshot.symbol_at(at).unwrap().unwrap();
    assert_eq!(symbol.signature, "pub function https_port() -> Int");
    assert_eq!(snapshot.definition(at).unwrap(), Some(declaration.clone()));
    let assert_locations = |actual: Vec<Location>, expected: &[Location]| {
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        assert!(
            expected.iter().all(|location| actual.contains(location)),
            "{actual:?}"
        );
    };
    assert_locations(
        snapshot.references(at, false).unwrap(),
        &[import.clone(), call.clone()],
    );
    let all = [import, call, declaration];
    assert_locations(snapshot.references(at, true).unwrap(), &all);
    assert_locations(snapshot.rename(at, "secure_port").unwrap().unwrap(), &all);
}
