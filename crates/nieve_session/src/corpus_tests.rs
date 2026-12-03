//! Everything the editor queries report for the example corpus, compared with a recorded
//! snapshot (`snapshots/corpus.txt`). Run with `NIEVE_BLESS=1` to record a change on purpose,
//! then review the diff: it is the behavior change.

use std::fmt::Write as _;
use std::path::Path;

use super::{FilePosition, Session, Snapshot, SourceFile, scope_tests::corpus};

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

fn examples() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap()
}

fn name(snapshot: &Snapshot, file: SourceFile) -> String {
    let path = snapshot.path(file).as_path();
    path.strip_prefix(examples())
        .unwrap_or(path)
        .display()
        .to_string()
}

fn report() -> String {
    let mut session = Session::new();
    let units = corpus(&mut session);
    let snapshot = session.snapshot();
    let layout: Vec<_> = ["basic", "cold_chain", "upload_client"]
        .iter()
        .map(|package| examples().join("packages").join(package))
        .collect();
    let mut out = String::new();
    for &package in &units {
        let root = package.root(&snapshot.db).as_path();
        let _ = writeln!(
            out,
            "== {}",
            root.strip_prefix(examples()).unwrap_or(root).display()
        );
        let with_layout = layout.iter().any(|path| path == root);
        for &file in snapshot.package_files(package) {
            let _ = writeln!(out, "-- {}", name(&snapshot, file));
            for diagnostic in snapshot.diagnostics(package, file).unwrap().unwrap() {
                let span = diagnostic.span;
                let _ = writeln!(out, "diag {} {span:?}", diagnostic.code);
            }
            for throws in snapshot.inferred_throws(package, file).unwrap() {
                let _ = writeln!(out, "throws {} {}", throws.offset, throws.label);
            }
            for (offset, hint) in snapshot.binding_type_hints(package, file).unwrap() {
                let _ = writeln!(out, "hint {offset} {hint}");
            }
            let text = snapshot.text(file);
            let mut offsets = token_starts(&text);
            if with_layout {
                offsets.push(text.len());
            }
            for offset in offsets {
                let at = FilePosition {
                    package,
                    file,
                    offset,
                };
                if let Some((target, symbol)) = snapshot.symbol_at(at).unwrap() {
                    let _ = writeln!(
                        out,
                        "@{offset} {:?} {}:{:?} {}",
                        symbol.kind,
                        name(&snapshot, target),
                        symbol.definition,
                        symbol.signature
                    );
                    let definition = snapshot.definition(at).unwrap().map(|location| {
                        format!("{}:{:?}", name(&snapshot, location.file), location.span)
                    });
                    let references: Vec<_> = snapshot
                        .references(at, true)
                        .unwrap()
                        .into_iter()
                        .map(|location| {
                            format!("{}:{:?}", name(&snapshot, location.file), location.span)
                        })
                        .collect();
                    let _ = writeln!(
                        out,
                        "  definition {definition:?} references {}",
                        references.join(" ")
                    );
                }
                if let Some(help) = snapshot.call_signature(at).unwrap() {
                    let labels: Vec<_> = help
                        .signatures
                        .iter()
                        .map(|signature| {
                            format!("{}/{}", signature.label, signature.parameters.len())
                        })
                        .collect();
                    let _ = writeln!(
                        out,
                        "@{offset} help {:?} {}",
                        help.active_parameter,
                        labels.join(" | ")
                    );
                }
                if with_layout {
                    let names: Vec<_> = snapshot
                        .completions(at)
                        .unwrap()
                        .into_iter()
                        .map(|item| item.name.into_owned())
                        .collect();
                    let _ = writeln!(out, "@{offset} complete {}", names.join(","));
                    let renamed = snapshot.rename(at, "renamed_name").unwrap().map(|spans| {
                        spans
                            .into_iter()
                            .map(|location| {
                                format!("{}:{:?}", name(&snapshot, location.file), location.span)
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                    let _ = writeln!(out, "@{offset} rename {renamed:?}");
                }
            }
            if with_layout {
                for fix in snapshot.import_fixes(package, file, 0..text.len()).unwrap() {
                    let _ = writeln!(
                        out,
                        "fix {} {} {} {:?}",
                        fix.module, fix.name, fix.offset, fix.insertion
                    );
                }
            }
        }
    }
    out
}

#[test]
fn corpus_queries_match_the_recorded_snapshot() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/snapshots/corpus.txt");
    let actual = report();
    if std::env::var_os("NIEVE_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    if actual != expected {
        let line = actual
            .lines()
            .zip(expected.lines())
            .position(|(actual, expected)| actual != expected)
            .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
        panic!(
            "corpus report differs from {} at line {}:\n  recorded: {:?}\n  now:      {:?}\nRun with NIEVE_BLESS=1 to record the new behavior, then review the diff.",
            path.display(),
            line + 1,
            expected.lines().nth(line),
            actual.lines().nth(line)
        );
    }
}
