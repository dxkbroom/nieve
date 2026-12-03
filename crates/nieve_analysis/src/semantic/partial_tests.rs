use indoc::indoc;

fn codes(source: &str) -> Vec<&'static str> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn holes_specialize_a_call_instead_of_invoking_it() {
    let source = indoc! {r#"
        function multiply(_ x: Int, _ y: Int) -> Int { x }
        function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
            action(value)
        }
        function run() -> Int {
            let double: function(_ x: Int) -> Int = multiply($, 2);
            apply(double, 3)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn two_holes_remain_binary_unlike_a_shared_lambda_parameter() {
    let source = indoc! {r#"
        function multiply(_ x: Int, _ y: Int) -> Int { x }
        function apply_binary(
            _ action: function(_ left: Int, _ right: Int) -> Int,
            _ left: Int,
            _ right: Int
        ) -> Int {
            action(left, right)
        }
        function apply_unary(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
            action(value)
        }
        function run() -> Int {
            apply_binary(multiply($, $), 2, 3);
            apply_unary({ multiply($0, $0) }, 4)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn remaining_parameters_keep_their_labels() {
    let source = indoc! {r#"
        function connect(host: String, port: Int) -> Int { 1 }
        function apply(_ action: function(port: Int) -> Int) -> Int {
            action(port: 8080)
        }
        function run() -> Int {
            apply(connect(host: "localhost", port: $))
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_hole_outside_a_call_argument_is_an_error() {
    assert_eq!(
        codes("function run() -> Int { $ }"),
        ["nv::semantic::partial_hole"]
    );
}

#[test]
fn a_labeled_hole_does_not_become_positional() {
    let source = indoc! {r#"
        function connect(host: String, port: Int) -> Int { 1 }
        function apply(_ action: function(_ port: Int) -> Int) -> Int {
            action(8080)
        }
        function run() -> Int {
            apply(connect(host: "localhost", port: $))
        }
    "#};
    assert_eq!(codes(source), ["nv::semantic::argument_type"]);
}
