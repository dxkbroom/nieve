//! Editor queries on string literals and interpolation holes.

use super::{FilePosition, PackageData, Session, SourceFile};
use indoc::indoc;

fn open(text: &str) -> (Session, PackageData, SourceFile) {
    let mut session = Session::new();
    let path = nieve_base::VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(path, text.into());
    let package = session.set_package(
        nieve_base::VfsPath::in_memory("/memory"),
        super::PackageKind::Detached,
        None,
        vec![file],
    );
    (session, package, file)
}

const ROW: &str = indoc! {r#"
    function row(_ index: Int, _ name: String) -> String {
        "\(index, width: 4) | \(name)"
    }
"#};

#[test]
fn hover_on_a_hole_shows_the_chosen_interpolate_overload() {
    let (session, package, file) = open(ROW);
    let snapshot = session.snapshot();
    let offset = ROW.find("\\(index").unwrap();
    let (_, symbol) = snapshot
        .symbol_at(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("the hole resolves");
    assert!(
        symbol.signature.contains("interpolate"),
        "{}",
        symbol.signature
    );
    assert!(symbol.signature.contains("width"), "{}", symbol.signature);
}

#[test]
fn definition_on_a_hole_goes_to_the_overload() {
    let (session, package, file) = open(ROW);
    let snapshot = session.snapshot();
    let offset = ROW.find("\\(name").unwrap();
    let location = snapshot
        .definition(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("the hole resolves");
    let text = snapshot.text(location.file);
    assert!(
        text[location.span.clone()].contains("interpolate"),
        "{}",
        &text[location.span.clone()]
    );
}

#[test]
fn definition_on_a_hole_label_goes_to_its_parameter() {
    let (session, package, file) = open(ROW);
    let snapshot = session.snapshot();
    let offset = ROW.find("width").unwrap() + 1;
    let location = snapshot
        .definition(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("the label resolves");
    let text = snapshot.text(location.file);
    assert!(
        text[location.span.clone()].contains("width"),
        "{}",
        &text[location.span.clone()]
    );
}

#[test]
fn completion_in_a_hole_offers_the_overload_labels() {
    let text = indoc! {r#"
        function row(_ index: Int) -> String {
            "\(index, )"
        }
    "#};
    let (session, package, file) = open(text);
    let snapshot = session.snapshot();
    let offset = text.find(", )").unwrap() + 2;
    let names: Vec<String> = snapshot
        .completions(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .into_iter()
        .map(|completion| completion.name.into_owned())
        .collect();
    for label in ["width", "fill", "align"] {
        assert!(
            names.iter().any(|name| name.starts_with(label)),
            "{label} in {names:?}"
        );
    }
}

#[test]
fn signature_help_in_a_hole_shows_the_overloads() {
    let (session, package, file) = open(ROW);
    let snapshot = session.snapshot();
    let offset = ROW.find("width").unwrap();
    let help = snapshot
        .call_signature(FilePosition {
            package,
            file,
            offset,
        })
        .unwrap()
        .expect("signature help in a hole");
    assert!(!help.signatures.is_empty());
}

fn codes(text: &str) -> Vec<(String, String)> {
    let (session, package, file) = open(text);
    session
        .snapshot()
        .diagnostics(package, file)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|diagnostic| (diagnostic.code.to_owned(), diagnostic.message))
        .collect()
}

#[test]
fn labels_that_no_overload_takes_report_argument_label() {
    let text = indoc! {r#"
        function f(_ n: Int) -> String {
            "\(n, radix: .Hex, places: 2)"
        }
    "#};
    let found = codes(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "nv::semantic::argument_label", "{found:?}");
    assert!(found[0].1.contains("places"), "{found:?}");
}

#[test]
fn a_tie_between_unlabeled_overloads_stays_ambiguous() {
    let text = indoc! {r#"
        #![scope::import(nv::text, types: [StringBuilder])]

        struct Tag {
            name: String,
        }

        pub impl nv::op::interpolate for StringBuilder {
            function interpolate(var self, _ value: Tag, first: Int = 0) -> Unit {
                self.append(value.name);
            }

            function interpolate(var self, _ value: Tag, second: Int = 0) -> Unit {
                self.append("tag");
            }
        }

        function f(_ tag: Tag) -> String {
            "\(tag)"
        }
    "#};
    let found = codes(text);
    assert!(
        found
            .iter()
            .any(|(code, _)| code == "nv::semantic::ambiguous_call"),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .all(|(code, _)| code != "nv::semantic::not_interpolatable"),
        "{found:?}"
    );
}

#[test]
fn a_value_without_display_is_not_interpolatable() {
    let text = indoc! {r#"
        struct Point {
            x: Int,
        }

        function f(_ point: Point) -> String {
            "\(point)"
        }
    "#};
    let found = codes(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "nv::semantic::not_interpolatable", "{found:?}");
}

