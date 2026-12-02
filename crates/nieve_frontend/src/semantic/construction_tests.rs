use crate::parse;

fn codes(source: &str) -> Vec<&'static str> {
    parse(source)
        .unwrap()
        .diagnostics(source)
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn fields_allow_overrides_at_construction_and_enforce_writability_afterward() {
    let fields = "const INITIAL_DELAY = 250;
struct Retry { let limit: Int = 3, var delay: Int = INITIAL_DELAY, }";
    let cases = [
        (
            "var policy = Retry(limit: 5); policy.delay = 500; policy = Retry(); policy.delay",
            None,
        ),
        (
            "var policy = Retry(); policy.limit = 5; policy.limit",
            Some("nv::semantic::immutable_assignment"),
        ),
        (
            "let policy = Retry(); policy.delay = 5; policy.delay",
            Some("nv::semantic::immutable_assignment"),
        ),
        (
            "var policy = Retry(); policy = true; policy.delay",
            Some("nv::semantic::assignment_type"),
        ),
        (
            "Retry(delay: 2, delay: 3).delay",
            Some("nv::semantic::duplicate_field"),
        ),
        (
            "Retry(duration: 4).delay",
            Some("nv::semantic::unknown_field"),
        ),
        (
            "Retry(delay: true).delay",
            Some("nv::semantic::argument_type"),
        ),
    ];
    for (body, expected) in cases {
        let source = format!("{fields}\nfunction run() -> Int {{ {body} }}");
        assert_eq!(
            codes(&source),
            expected.into_iter().collect::<Vec<_>>(),
            "{body}"
        );
    }
    assert_eq!(
        codes(
            "struct Chunk { offset: Int, size: Int, } function make() -> Chunk { Chunk(size: 16) }"
        ),
        ["nv::semantic::missing_field"]
    );
    assert_eq!(
        codes("const SIZE = 4; function f(SIZE: Int) -> Int { const HALF = SIZE; 0 }"),
        ["nv::semantic::nonconstant_initializer"]
    );
}

#[test]
fn omitted_defaults_bind_earlier_parameters_and_respect_inferred_types() {
    assert!(codes("function policy(_ deadline: Int, delay: Int = deadline, attempts: Int = 3) -> Int { delay }
function run() -> Int { policy(3000, attempts: 5) }").is_empty());
    assert_eq!(
        codes("function policy(delay: Int = attempts, attempts: Int = 3) -> Int { delay }"),
        ["nv::semantic::default_parameter_scope"]
    );
    let header = "function [T] choose(_ value: T, fallback: T = 1) -> T { fallback }";
    assert!(codes(&format!("{header}\nfunction run() -> Int {{ choose(2) }}")).is_empty());
    assert!(
        codes(&format!(
            "{header}\nfunction run() -> Bool {{ choose(true, fallback: false) }}"
        ))
        .is_empty()
    );
    assert_eq!(
        codes(&format!(
            "{header}\nfunction run() -> Bool {{ choose(true) }}"
        )),
        ["nv::semantic::default_argument_type"]
    );
    assert_eq!(
        codes(
            "function [T] choose(value: T = 1) -> T { value } function run() -> Int { choose() }"
        ),
        ["nv::semantic::cannot_infer_type_argument"]
    );
    assert_eq!(
        codes(
            "function submit(job: Int) -> Int { job }
function submit(job: Int, priority: Int = 0) -> Int { job }
function run() -> Int { submit(job: 1) }"
        ),
        ["nv::semantic::ambiguous_call"]
    );
}

#[test]
fn custom_initializers_control_construction_and_propagate_errors() {
    let header = "struct Invalid {} struct Unexpected {}
struct Chunk {
    offset: Int,
    length: Int,
    var attempts: Int = 0,
    init(offset: Int, length: Int) throws Invalid { Self { offset: offset, length: length } }
    init(start: Int, end: Int) throws Invalid { Self(offset: start, length: subtract(end, start)) }
}";
    assert!(
        codes(&format!(
            "{header}\nfunction resume() -> Chunk throws Invalid {{ Chunk(start: 0, end: 16) }}"
        ))
        .is_empty()
    );
    assert_eq!(
        codes(&format!(
            "{header}\nfunction resume() -> Chunk throws Unexpected {{ Chunk(start: 0, end: 16) }}"
        )),
        ["nv::semantic::escaping_error"]
    );
    assert_eq!(
        codes(&format!(
            "{header}\nfunction resume() -> Chunk {{ Chunk(offset: 0, length: 16, attempts: 10) }}"
        )),
        ["nv::semantic::no_match"]
    );
    assert_eq!(
        codes("struct Chunk { offset: Int, init(offset: Int) { Self(offset: offset) } }"),
        ["nv::semantic::initializer_cycle"]
    );
    assert_eq!(
        codes(
            "struct Invalid {} function fail() -> Int throws Invalid { throw(Invalid()) }
function retry(count: Int = fail()) -> Int { count }"
        ),
        ["nv::semantic::escaping_error"]
    );
}

#[test]
fn completes_fields_after_an_incomplete_projection() {
    let source = "struct Retry { delay: Int = 3, } function choose() -> Int { Retry(). }";
    let offset = source.find(". ").unwrap() + 1;
    let completions = parse(source).unwrap().completions(source, offset);
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].name, "delay");
}

#[test]
fn completes_parameters_inside_initializers_and_defaults() {
    let source = "struct Chunk {
    offset: Int,
    init(start: Int, end: Int = start) { Self { offset: start } }
}";
    let parsed = parse(source).unwrap();
    for prefix in ["= st", "offset: st"] {
        let offset = source.find(prefix).unwrap() + prefix.len();
        let items = parsed.completions(source, offset);
        assert!(items.iter().any(|item| item.name == "start"), "{prefix}");
    }
}

#[test]
fn unreachable_code_is_reported_and_does_not_add_escaping_errors() {
    let source = "struct OutOfSpace {} struct BadRange {}
function fail() -> Int {
    throw(OutOfSpace());
    let john = 10;
    throw(BadRange())
}
function resume() -> Int { fail() }";
    let parsed = parse(source).unwrap();
    let analysis = crate::analyze_files(&[(&parsed, source)]);
    let warnings = analysis.diagnostics(0);
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(crate::Diagnostic::is_warning));
    assert_eq!(&source[warnings[0].span.clone()], "let john = 10;");
    assert_eq!(&source[warnings[1].span.clone()], "throw(BadRange())");
    let labels: Vec<_> = analysis
        .inferred_throws(0)
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(labels, ["throws OutOfSpace", "throws OutOfSpace"]);
}

#[test]
fn a_conditional_throw_leaves_other_paths_reachable() {
    let source = "struct Invalid {}
function fail_if(_ invalid: Bool) -> Int {
    if invalid { throw(Invalid()); };
    10
}";
    assert!(codes(source).is_empty());
}

#[test]
fn generic_thrown_types_follow_call_arguments() {
    let source = "struct Invalid {}
function [E] fail(error: E) -> Int { throw(error) }
function resume() -> Int { fail(error: Invalid()) }";
    let parsed = parse(source).unwrap();
    let analysis = crate::analyze_files(&[(&parsed, source)]);
    assert!(analysis.diagnostics(0).is_empty());
    let labels: Vec<_> = analysis
        .inferred_throws(0)
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(labels, ["throws E", "throws Invalid"]);
    let (_, symbol) = analysis
        .symbol_at(0, source.rfind("fail").unwrap())
        .unwrap();
    assert!(symbol.signature.ends_with("throws Invalid"));
}

#[test]
fn throws_never_requires_an_infallible_body_and_contributes_no_effect() {
    let source = "struct Invalid {}
function read() -> Int throws Never { 1 }
function resume() -> Int { read() }
function fail() -> Int throws Never { throw(Invalid()) }";
    let parsed = parse(source).unwrap();
    let analysis = crate::analyze_files(&[(&parsed, source)]);
    assert!(analysis.inferred_throws(0).is_empty());
    assert_eq!(analysis.diagnostics(0).len(), 1);
    assert_eq!(
        analysis.diagnostics(0)[0].code,
        "nv::semantic::escaping_error"
    );
}

#[test]
fn initializer_declaration_places_inferred_throws_after_parameters() {
    let source = "struct Invalid {}
struct Chunk {
    init() // Validation always fails here.
    { throw(Invalid()) }
}";
    let parsed = parse(source).unwrap();
    let files = [(&parsed, source)];
    let analysis = crate::analyze_files(&files);
    assert!(analysis.diagnostics(0).is_empty());
    let initializers = analysis.callable_declarations(&files, 0, Some("Chunk"));
    assert_eq!(initializers.len(), 1);
    assert_eq!(
        initializers[0].declaration,
        "init() throws Invalid // Validation always fails here.\n    { throw(Invalid()) }"
    );
}
