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
fn insertion_topic_and_bare_stages_are_equivalent() {
    let prelude = indoc! {r#"
        function transform(_ value: Int, _ a: Int, _ b: Int) -> Int { value }
        function normalize(_ value: Int) -> Int { value }
        function trim(_ value: String) -> String { value }
        function lowercase(_ value: String) -> String { value }
        function name_of(_ value: Int) -> Int { value }
    "#};
    assert!(
        codes(&format!(
            "{prelude}\nfunction run(_ value: Int) -> Int {{ value |> transform(2, 3) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfunction run(_ value: Int) -> Int {{ value |> transform(2, $$, 3) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfunction run(_ value: Int) -> Int {{ value |> normalize($$) }}"
        ))
        .is_empty()
    );
    assert!(
        codes(&format!(
            "{prelude}\nfunction run(_ value: String) -> String {{ value |> trim |> lowercase }}"
        ))
        .is_empty()
    );
}

#[test]
fn labeled_first_parameter_rejects_insertion() {
    let source = indoc! {r#"
        function connect(host: String, port: Int) -> Int { 1 }
        function run() -> Int { "localhost" |> connect(port: 8080) }
    "#};
    assert_eq!(codes(source), ["nv::semantic::pipeline_insertion"]);
    assert!(
        messages(source)
            .iter()
            .any(|message| message.contains("`host`")),
        "{:?}",
        messages(source)
    );
    assert!(
        codes(indoc! {r#"
            function connect(host: String, port: Int) -> Int { 1 }
            function run() -> Int { "localhost" |> connect(host: $$, port: 8080) }
        "#})
        .is_empty()
    );
}

#[test]
fn pipeline_input_is_a_value_used_once() {
    assert!(
        codes(indoc! {r#"
            function load_user() -> Int { 1 }
            function compare(_ left: Int, _ right: Int) -> Bool { true }
            function run() -> Bool { load_user() |> compare($$, $$) }
        "#})
        .is_empty()
    );
}

#[test]
fn existing_operation_pipelines_still_type_check() {
    let source = indoc! {r#"
        #![scope::import(nv::op, members: [multiply, concat, equals, get])]
        #![scope::import(nv::num, as: Numeric)]
        function integer(_ value: Numeric::Int64) -> Int {
            value |> add(2) |> multiply(3)
        }
        function text(_ left: String, _ right: String) -> Bool {
            left |> concat(right) |> equals(right)
        }
        function first(_ values: List<Int>) -> Option<Int> {
            values |> get(at: 0)
        }
    "#};
    assert!(codes(source).is_empty(), "{:?}", codes(source));
}

#[test]
fn a_bare_stage_that_is_not_callable_is_an_error() {
    assert_eq!(
        codes(indoc! {r#"
            function run(_ value: Int) -> Int { value |> 1 }
        "#}),
        ["nv::semantic::pipeline_stage"]
    );
}
