use crate::Code;
use indoc::indoc;

fn codes(source: &str) -> Vec<Code> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect()
}

fn messages(source: &str) -> Vec<String> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect()
}

#[test]
fn insertion_topic_and_bare_stages_are_equivalent() {
    let prelude = indoc! {r#"
        fn transform(_ value: Int, _ a: Int, _ b: Int) -> Int { value }
        fn normalize(_ value: Int) -> Int { value }
        fn trim(_ value: String) -> String { value }
        fn lowercase(_ value: String) -> String { value }
        fn name_of(_ value: Int) -> Int { value }
    "#};
    assert!(
        codes(&format!(
            "{prelude}\nfn run(_ value: Int) -> Int {{ value |> transform(2, 3) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfn run(_ value: Int) -> Int {{ value |> transform(2, $$, 3) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfn run(_ value: Int) -> Int {{ value |> normalize($$) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfn run(_ value: String) -> String {{ value |> trim |> lowercase }}"
        ))
        .is_empty()
    );
}

#[test]
fn labeled_first_parameter_rejects_insertion() {
    let source = indoc! {r#"
        fn connect(host: String, port: Int) -> Int { 1 }
        fn run() -> Int { "localhost" |> connect(port: 8080) }
    "#};
    assert_eq!(codes(source), [Code::PipelineInsertion]);
    assert!(
        messages(source)
            .iter()
            .any(|message| message.contains("`host`")),
        "{:?}",
        messages(source)
    );
    assert!(
        codes(indoc! {r#"
            fn connect(host: String, port: Int) -> Int { 1 }
            fn run() -> Int { "localhost" |> connect(host: $$, port: 8080) }
        "#})
        .is_empty()
    );
}

#[test]
fn pipeline_input_is_a_value_used_once() {
    assert!(
        codes(indoc! {r#"
            fn load_user() -> Int { 1 }
            fn compare(_ left: Int, _ right: Int) -> Bool { true }
            fn run() -> Bool { load_user() |> compare($$, $$) }
        "#})
        .is_empty()
    );
}

#[test]
fn existing_operation_pipelines_still_type_check() {
    let source = indoc! {r#"
        #![scope::import(nv::op, members: [multiply, concat, equals, get])]
        #![scope::import(nv::num, as: Numeric)]
        fn integer(_ value: Numeric::Int64) -> Int {
            value |> add(2) |> multiply(3)
        }
        fn text(_ left: String, _ right: String) -> Bool {
            left |> concat(right) |> equals(right)
        }
        fn first(_ values: List<Int>) -> Option<Int> {
            values |> get(at: 0)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn nested_pipelines_and_trailing_lambda_stages_type_check() {
    let source = indoc! {r#"
        struct User { active: Bool, name: String }
        fn filter(_ users: List<User>, _ keep: fn(_ user: User) -> Bool) -> List<User> {
            users
        }
        fn map(_ users: List<User>, _ transform: fn(_ user: User) -> String) -> List<String> {
            []
        }
        fn trim(_ value: String) -> String { value }
        fn names(_ users: List<User>) -> List<String> {
            users |> filter { $0.active } |> map { $0.name |> trim }
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_lambda_does_not_capture_the_outer_pipeline_topic() {
    assert_eq!(
        codes(indoc! {r#"
            fn map(_ values: List<Int>, _ transform: fn(_ value: Int) -> Int) -> List<Int> {
                values
            }
            fn run(_ values: List<Int>) -> List<Int> {
                values |> map { $$ }
            }
        "#}),
        [Code::PipelineTopic]
    );
}

#[test]
fn method_pipeline_stages_use_the_receiver_type() {
    assert!(
        codes(indoc! {r#"
            struct User { active: Bool }
            impl User {
                fn kept(self, _ keep: fn(_ user: User) -> Bool) -> Bool {
                    keep(self)
                }
            }
            fn run(_ user: User) -> Bool {
                user |> $$.kept { $0.active }
            }
        "#})
        .is_empty()
    );
}

#[test]
fn a_bare_stage_that_is_not_callable_is_an_error() {
    assert_eq!(
        codes(indoc! {r#"
            fn run(_ value: Int) -> Int { value |> 1 }
        "#}),
        [Code::PipelineStage]
    );
}
