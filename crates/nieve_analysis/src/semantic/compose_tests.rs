use indoc::indoc;

fn codes(source: &str) -> Vec<&'static str> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

fn messages(source: &str) -> Vec<String> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect()
}

#[test]
fn composition_keeps_the_first_input_and_last_return() {
    let source = indoc! {r#"
        function plus(_ x: Int, _ y: Int) -> Int { x }
        function as_text(_ value: Int) -> String { "1" }
        function run() -> function(_ x: Int, _ y: Int) -> String {
            plus >> as_text
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn composition_threads_partial_application_stages() {
    let source = indoc! {r#"
        function trim(_ value: String) -> String { value }
        function lowercase(_ value: String) -> String { value }
        function replace(_ value: String, _ from: String, with: String) -> String { value }
        function run() -> function(_ value: String) -> String {
            trim >> lowercase >> replace($, "-", with: "_")
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_labeled_later_stage_needs_an_adapter() {
    assert_eq!(
        codes(indoc! {r#"
            function identity(_ value: String) -> String { value }
            function greet(to name: String) -> String { name }
            function run() -> function(_ value: String) -> String {
                identity >> greet
            }
        "#}),
        ["nv::semantic::composition_stage"]
    );
    assert!(
        codes(indoc! {r#"
            function identity(_ value: String) -> String { value }
            function greet(to name: String) -> String { name }
            function run() -> function(_ value: String) -> String {
                identity >> { value -> greet(to: value) }
            }
        "#})
        .is_empty(),
        "{:?}",
        codes(indoc! {r#"
            function identity(_ value: String) -> String { value }
            function greet(to name: String) -> String { name }
            function run() -> function(_ value: String) -> String {
                identity >> { value -> greet(to: value) }
            }
        "#})
    );
}

#[test]
fn a_call_in_composition_is_not_a_hole() {
    assert_eq!(
        codes(indoc! {r#"
            function multiply(_ x: Int, _ y: Int) -> Int { x }
            function run() -> Int {
                multiply(2) >> multiply
            }
        "#}),
        [
            "nv::semantic::argument_count",
            "nv::semantic::composition_stage"
        ]
    );
}

#[test]
fn composition_runs_a_factory_during_construction() {
    let source = indoc! {r#"
        function trim(_ value: String) -> String { value }
        function create_normalizer(_ config: Int) -> function(_ value: String) -> String {
            trim
        }
        function run() -> function(_ value: String) -> String {
            create_normalizer(1) >> trim
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn composition_merges_throws() {
    let source = indoc! {r#"
        struct ReadError {}
        struct WriteError {}
        function load(_ path: String) -> String throws ReadError { path }
        function save(_ text: String) -> String throws WriteError { text }
        type Errors = ReadError | WriteError;
        type Loader = function(_ path: String) -> String throws Errors;
        function run() -> Loader {
            load >> save
        }
    "#};
    assert!(
        codes(source).is_empty(),
        "{:?} {:?}",
        codes(source),
        messages(source)
    );
}
