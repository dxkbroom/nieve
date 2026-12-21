use crate::Code;
use indoc::indoc;

fn codes(source: &str) -> Vec<Code> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect()
}

#[test]
fn holes_specialize_a_call_instead_of_invoking_it() {
    let source = indoc! {r#"
        fn multiply(_ x: Int, _ y: Int) -> Int { x }
        fn apply(_ action: fn(_ value: Int) -> Int, _ value: Int) -> Int {
            action(value)
        }
        fn run() -> Int {
            let double: fn(_ x: Int) -> Int = multiply($, 2);
            apply(double, 3)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn two_holes_remain_binary_unlike_a_shared_lambda_parameter() {
    let source = indoc! {r#"
        fn multiply(_ x: Int, _ y: Int) -> Int { x }
        fn apply_binary(
            _ action: fn(_ left: Int, _ right: Int) -> Int,
            _ left: Int,
            _ right: Int
        ) -> Int {
            action(left, right)
        }
        fn apply_unary(_ action: fn(_ value: Int) -> Int, _ value: Int) -> Int {
            action(value)
        }
        fn run() -> Int {
            apply_binary(multiply($, $), 2, 3);
            apply_unary({ multiply($0, $0) }, 4)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn remaining_parameters_keep_their_labels() {
    let source = indoc! {r#"
        fn connect(host: String, port: Int) -> Int { 1 }
        fn apply(_ action: fn(port: Int) -> Int) -> Int {
            action(port: 8080)
        }
        fn run() -> Int {
            apply(connect(host: "localhost", port: $))
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_hole_outside_a_call_argument_is_an_error() {
    assert_eq!(codes("fn run() -> Int { $ }"), [Code::PartialHole]);
}

#[test]
fn bound_argument_effects_belong_to_construction() {
    let source = indoc! {r#"
        struct TokenError {}
        fn load_token() -> String throws TokenError { "t" }
        fn send_message(_ body: String, token: String) -> Int { 1 }
        fn build() -> fn(_ body: String) -> Int {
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
            type Sender = fn(_ body: String) -> Int;
            fn load_token() -> String throws TokenError { "t" }
            fn send_message(_ body: String, token: String) -> Int { 1 }
            fn build() -> Sender throws Other {
                send_message($, token: load_token())
            }
        "#}),
        [Code::EscapingError]
    );
    assert!(
        codes(indoc! {r#"
            struct TokenError {}
            type Sender = fn(_ body: String) -> Int;
            fn load_token() -> String throws TokenError { "t" }
            fn send_message(_ body: String, token: String) -> Int { 1 }
            fn build() -> Sender throws TokenError {
                send_message($, token: load_token())
            }
        "#})
        .is_empty()
    );
    let invoke = indoc! {r#"
        struct TokenError {}
        type Sender = fn(_ body: String) -> Int;
        fn load_token() -> String throws TokenError { "t" }
        fn send_message(_ body: String, token: String) -> Int { 1 }
        fn later(_ send: Sender) -> Int {
            send("hi")
        }
        fn build() -> Sender throws TokenError {
            send_message($, token: load_token())
        }
    "#};
    assert!(codes(invoke).is_empty(), "{:?}", codes(invoke));
}

#[test]
fn a_defaulted_remaining_parameter_can_be_omitted() {
    let source = indoc! {r#"
        fn connect(host: String, port: Int = 443) -> Int { 1 }
        fn run() -> Int {
            let local = connect(host: "localhost", port: $);
            local()
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_labeled_hole_does_not_become_positional() {
    let source = indoc! {r#"
        fn connect(host: String, port: Int) -> Int { 1 }
        fn apply(_ action: fn(_ port: Int) -> Int) -> Int {
            action(8080)
        }
        fn run() -> Int {
            apply(connect(host: "localhost", port: $))
        }
    "#};
    assert_eq!(codes(source), [Code::ArgumentType]);
}
