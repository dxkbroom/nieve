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
fn bound_argument_effects_belong_to_construction() {
    let source = indoc! {r#"
        struct TokenError {}
        function load_token() -> String throws TokenError { "t" }
        function send_message(_ body: String, token: String) -> Int { 1 }
        function build() -> function(_ body: String) -> Int {
            send_message($, token: load_token())
        }
    "#};
    let analyzed = crate::test_support::Analyzed::source(source);
    assert!(
        analyzed.diagnostics().is_empty(),
        "{:?}",
        analyzed.diagnostics()
    );
    let labels: Vec<_> = analyzed
        .analysis()
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert!(
        labels.iter().any(|label| label.contains("TokenError")),
        "{labels:?}"
    );

    assert_eq!(
        codes(indoc! {r#"
            struct TokenError {}
            struct Other {}
            type Sender = function(_ body: String) -> Int;
            function load_token() -> String throws TokenError { "t" }
            function send_message(_ body: String, token: String) -> Int { 1 }
            function build() -> Sender throws Other {
                send_message($, token: load_token())
            }
        "#}),
        ["nv::semantic::escaping_error"]
    );
    assert!(
        codes(indoc! {r#"
            struct TokenError {}
            type Sender = function(_ body: String) -> Int;
            function load_token() -> String throws TokenError { "t" }
            function send_message(_ body: String, token: String) -> Int { 1 }
            function build() -> Sender throws TokenError {
                send_message($, token: load_token())
            }
        "#})
        .is_empty()
    );
    let invoke = indoc! {r#"
        struct TokenError {}
        type Sender = function(_ body: String) -> Int;
        function load_token() -> String throws TokenError { "t" }
        function send_message(_ body: String, token: String) -> Int { 1 }
        function later(_ send: Sender) -> Int {
            send("hi")
        }
        function build() -> Sender throws TokenError {
            send_message($, token: load_token())
        }
    "#};
    assert!(codes(invoke).is_empty(), "{:?}", codes(invoke));
}

#[test]
fn a_defaulted_remaining_parameter_can_be_omitted() {
    let source = indoc! {r#"
        function connect(host: String, port: Int = 443) -> Int { 1 }
        function run() -> Int {
            let local = connect(host: "localhost", port: $);
            local()
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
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
