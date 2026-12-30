use crate::Code;
use indoc::{formatdoc, indoc};

fn codes(source: &str) -> Vec<Code> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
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
            Some(Code::ImmutableAssignment),
        ),
        (
            "let policy = Retry(); policy.delay = 5; policy.delay",
            Some(Code::ImmutableAssignment),
        ),
        (
            "var policy = Retry(); policy = true; policy.delay",
            Some(Code::AssignmentType),
        ),
        (
            "Retry(delay: 2, delay: 3).delay",
            Some(Code::DuplicateField),
        ),
        ("Retry(duration: 4).delay", Some(Code::UnknownField)),
        ("Retry(delay: true).delay", Some(Code::ArgumentType)),
    ];
    for (body, expected) in cases {
        let source = formatdoc! {r#"
            {fields}
            fn run() -> Int {{ {body} }}"#};
        assert_eq!(
            codes(&source),
            expected.into_iter().collect::<Vec<_>>(),
            "{body}"
        );
    }
    assert_eq!(
        codes("struct Chunk { offset: Int, size: Int, } fn make() -> Chunk { Chunk(size: 16) }"),
        [Code::MissingField]
    );
    assert_eq!(
        codes("const SIZE = 4; fn f(SIZE: Int) -> Int { const HALF = SIZE; 0 }"),
        [Code::NonconstantInitializer]
    );
}

#[test]
fn omitted_defaults_bind_earlier_parameters_and_respect_inferred_types() {
    assert!(
        codes(
            "fn policy(_ deadline: Int, delay: Int = deadline, attempts: Int = 3) -> Int { delay }
fn run() -> Int { policy(3000, attempts: 5) }"
        )
        .is_empty()
    );
    assert_eq!(
        codes("fn policy(delay: Int = attempts, attempts: Int = 3) -> Int { delay }"),
        [Code::DefaultParameterScope]
    );
    let header = "fn choose<T>(_ value: T, fallback: T = 1) -> T { fallback }";
    assert!(
        codes(&formatdoc! {r#"
        {header}
        fn run() -> Int {{ choose(2) }}"#})
        .is_empty()
    );
    assert!(
        codes(&formatdoc! {r#"
            {header}
            fn run() -> Bool {{ choose(true, fallback: false) }}"#})
        .is_empty()
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn run() -> Bool {{ choose(true) }}"#}),
        [Code::DefaultArgumentType]
    );
    assert_eq!(
        codes("fn choose<T>(value: T = 1) -> T { value } fn run() -> Int { choose() }"),
        [Code::CannotInferTypeArgument]
    );
    assert_eq!(
        codes(
            "fn submit(job: Int) -> Int { job }
fn submit(job: Int, priority: Int = 0) -> Int { job }
fn run() -> Int { submit(job: 1) }"
        ),
        [Code::AmbiguousCall]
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
        codes(&formatdoc! {r#"
            {header}
            fn resume() -> Chunk throws Invalid {{ Chunk(start: 0, end: 16) }}"#})
        .is_empty()
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn resume() -> Chunk throws Unexpected {{ Chunk(start: 0, end: 16) }}"#}),
        [Code::EscapingError]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn resume() -> Chunk {{ Chunk(offset: 0, length: 16, attempts: 10) }}"#}),
        [Code::NoMatch]
    );
    assert_eq!(
        codes("struct Chunk { offset: Int, init(offset: Int) { Self(offset: offset) } }"),
        [Code::InitializerCycle]
    );
    assert_eq!(
        codes(
            "struct Invalid {} fn fail() -> Int throws Invalid { throw(Invalid()) }
fn retry(count: Int = fail()) -> Int { count }"
        ),
        [Code::EscapingError]
    );
}

#[test]
fn completes_fields_after_an_incomplete_projection() {
    let source = "struct Retry { delay: Int = 3, } fn choose() -> Int { Retry(). }";
    let offset = source.find(". ").unwrap() + 1;
    let analyzed = crate::test_support::Analyzed::source(source);
    let completions = analyzed.completions(offset);
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].name, "delay");
}

#[test]
fn completes_parameters_inside_initializers_and_defaults() {
    let source = "struct Chunk {
    offset: Int,
    init(start: Int, end: Int = start) { Self { offset: start } }
}";
    let analyzed = crate::test_support::Analyzed::source(source);
    for prefix in ["= st", "offset: st"] {
        let offset = source.find(prefix).unwrap() + prefix.len();
        let items = analyzed.completions(offset);
        assert!(items.iter().any(|item| item.name == "start"), "{prefix}");
    }
}

#[test]
fn unreachable_code_is_reported_and_does_not_add_escaping_errors() {
    let source = "struct OutOfSpace {} struct BadRange {}
fn fail() -> Int {
    throw(OutOfSpace());
    let john = 10;
    throw(BadRange())
}
fn resume() -> Int { fail() }";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    let warnings = analysis.diagnostics(crate::FileId::new(0));
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(crate::Diagnostic::is_warning));
    assert_eq!(&source[warnings[0].span.clone()], "let john = 10;");
    assert_eq!(&source[warnings[1].span.clone()], "throw(BadRange())");
    let labels: Vec<_> = analysis
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(labels, ["throws OutOfSpace", "throws OutOfSpace"]);
}

#[test]
fn a_conditional_throw_leaves_other_paths_reachable() {
    let source = "struct Invalid {}
fn fail_if(_ invalid: Bool) -> Int {
    if invalid { throw(Invalid()); };
    10
}";
    assert!(codes(source).is_empty());
}

#[test]
fn generic_thrown_types_follow_call_arguments() {
    let source = "struct Invalid {}
fn fail<E>(error: E) -> Int { throw(error) }
fn resume() -> Int { fail(error: Invalid()) }";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    assert!(analysis.diagnostics(crate::FileId::new(0)).is_empty());
    let labels: Vec<_> = analysis
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(labels, ["throws E", "throws Invalid"]);
    let (_, symbol) = analysis
        .symbol_at(crate::FileId::new(0), source.rfind("fail").unwrap())
        .unwrap();
    assert!(symbol.signature.ends_with("throws Invalid"));
}

#[test]
fn throws_never_requires_an_infallible_body_and_contributes_no_effect() {
    let source = "struct Invalid {}
fn read() -> Int throws Never { 1 }
fn resume() -> Int { read() }
fn fail() -> Int throws Never { throw(Invalid()) }";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    assert!(analysis.inferred_throws(crate::FileId::new(0)).is_empty());
    assert_eq!(analysis.diagnostics(crate::FileId::new(0)).len(), 1);
    assert_eq!(
        analysis.diagnostics(crate::FileId::new(0))[0].code,
        Code::EscapingError
    );
}

#[test]
fn initializer_declaration_places_inferred_throws_after_parameters() {
    let source = "struct Invalid {}
struct Chunk {
    init() // Validation always fails here.
    { throw(Invalid()) }
}";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    let files = analyzed.sources();
    assert!(analysis.diagnostics(crate::FileId::new(0)).is_empty());
    let initializers = analysis.callable_declarations(&files, crate::FileId::new(0), Some("Chunk"));
    assert_eq!(initializers.len(), 1);
    assert_eq!(
        initializers[0].declaration,
        indoc! {r#"
            init() throws Invalid // Validation always fails here.
                { throw(Invalid()) }"#}
    );
}

#[test]
fn checks_numeric_limits_and_preserves_literal_types() {
    let valid = r#"
const MIN = -0x8000_0000_0000_0000;
const MAX = 9_223_372_036_854_775_807;
const LARGE = #:UInt128(340282366920938463463374607431768211455);
const OPACITY = #:Float32(2.5e-1);
const LABEL = "ready\n\u{2744}";
fn port() -> UInt16 { #:UInt16(8080) }
fn byte() -> UInt8 { #:Byte(0xff) }
fn default_integer() -> Int64 { 1 }
fn default_float() -> Float64 { 1e5 }
"#;
    assert_eq!(crate::test_support::diagnostics(valid), []);

    for (expression, expected) in [
        ("9223372036854775808", Code::NumericLiteral),
        ("#:UInt8(256)", Code::NumericLiteral),
        ("#:UInt16(-1)", Code::NumericLiteral),
        ("#:Int8(1.0)", Code::NumericLiteral),
        ("#:Float32(1e40)", Code::NumericLiteral),
        ("1e400", Code::NumericLiteral),
        (r#""\u{d800}""#, Code::SyntaxStringEscape),
    ] {
        let source = format!("const VALUE = {expression};");
        let diagnostics = crate::test_support::diagnostics(&source);
        assert_eq!(diagnostics.len(), 1, "{expression}: {diagnostics:?}");
        assert_eq!(diagnostics[0].code, expected, "{expression}");
    }
}

#[test]
fn a_numeric_alias_uses_the_range_in_its_literal_declaration() {
    let source = indoc! {r#"
        const VALUE = #:Byte(255);
    "#};
    let mut analyzed = crate::test_support::Analyzed::source(source);
    assert!(analyzed.diagnostics().is_empty());
    analyzed.edit_bundled(|source| source.replace(r#"let max = "255";"#, r#"let max = "254";"#));
    let diagnostics = analyzed.diagnostics();
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("{diagnostics:?}");
    };
    assert_eq!(diagnostic.code, Code::NumericLiteral);
    assert_eq!(
        diagnostic.message,
        "numeric literal is out of range for `Byte`"
    );
    assert_eq!(&source[diagnostic.span.clone()], "255");
}

#[test]
fn checks_contextual_explicit_and_custom_collection_construction() {
    let source = r#"
struct Readings { values: Vec<Int> }
impl FromElements for Readings {
    type Element = Int;
    fn from_elements(_ values: Vec<Element>) -> Self {
        let checked: Vec<Element> = values;
        Readings(values: checked)
    }
}
struct Chart { values: Vec<Entry<String, Int>> }
impl FromEntries for Chart {
    type Key = String;
    type Value = Int;
    fn from_entries(_ values: Vec<Entry<Key, Value>>) -> Self {
        Chart(values: values)
    }
}

fn choose<T>(_ values: Set<T>) -> Set<T> { values }
fn empty<T>(_ exemplar: T, _ values: List<T>) -> List<T> { values }
fn pair<T>(_ left: List<T>, _ right: Set<T>) -> Set<T> { right }
fn entry_key(_ entry: Entry<String, Int>) -> String { entry.key }
fn accept(_ readings: Readings) -> Readings { readings }
fn from_context() -> Readings { accept([0]) }
fn chart() -> Chart { ["cold": 1, "cold": 2] }
fn nested() -> Map<String, List<Int>> {
    let unique: Set<Int> = choose([1, 2]);
    let inferred = pair([1], []);
    var mutable: Set<Int> = [];
    mutable = [2];
    let contextual: List<Int> = empty(0, []);
    let explicit = Readings [10, 20];
    let ordered: IndexMap<String, Int> = [:];
    ["cold": [], "warm": [2]]
}
"#;
    assert_eq!(crate::test_support::diagnostics(source), []);

    let outside = formatdoc! {r#"
        {source}
        fn outside(_ value: Element) -> Unit {{}}"#};
    let diagnostics = crate::test_support::diagnostics(&outside);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Code::UnknownType);

    for (body, code) in [
        ("let values = [];", Code::CollectionInference),
        ("let values = [1, true];", Code::CollectionItemType),
        ("let values: Set<UInt16> = [80];", Code::CollectionItemType),
        ("let values = Set [1: 2];", Code::CollectionTarget),
    ] {
        let source = format!("fn invalid() -> Unit {{ {body} }}");
        let diagnostics = crate::test_support::diagnostics(&source);
        assert_eq!(diagnostics.len(), 1, "{body}: {diagnostics:?}");
        assert_eq!(diagnostics[0].code, code, "{body}");
    }
}

#[test]
fn explicit_default_selects_one_overload_without_changing_its_value() {
    let source = "
fn choose(width: Int, height: Int = width) -> Int { height }
fn choose(width: Int, dpi: Int = 300) -> String { \"print\" }
fn screen() -> Int { choose(width: 800, height: default) }
fn print() -> String { choose(width: 800, dpi: default) }
fn ambiguous() -> Unit { choose(width: 800); }
struct Data { value: Int }
fn required(value: Int) -> Int { value }
fn member(_ default: Data) -> Int { required(value: default.value) }
fn invalid() -> Int { required(value: default) }
";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    let diagnostics = analysis.diagnostics(crate::FileId::new(0));
    assert_eq!(
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
        [Code::AmbiguousCall, Code::MissingDefault],
        "{diagnostics:?}"
    );
    let start = source.find("choose(width: 800);").unwrap();
    let fixes = analysis.call_fixes(crate::FileId::new(0), start..start + "choose".len());
    assert_eq!(fixes.len(), 2);
    for fix in fixes {
        let mut edited = source.to_owned();
        for (range, text) in fix.edits.into_iter().rev() {
            edited.replace_range(range, &text);
        }
        assert!(
            !crate::test_support::diagnostics(&edited)
                .iter()
                .any(|diagnostic| diagnostic.code == Code::AmbiguousCall)
        );
    }
}

#[test]
fn bundled_operations_resolve_in_isolated_sources() {
    let source = "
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
fn combined(_ values: Vec<Int>) -> Vec<Int> {
    concat(values, values)
}
";
    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    assert!(
        analysis.diagnostics(crate::FileId::new(0)).is_empty(),
        "{:?}",
        analysis.diagnostics(crate::FileId::new(0))
    );
    let position = source.find("add(2)").unwrap();
    let (file, symbol) = analysis.symbol_at(crate::FileId::new(0), position).unwrap();
    assert!(
        symbol
            .documentation
            .as_deref()
            .unwrap()
            .contains("64-bit integers")
    );
    assert!(symbol.origin.as_deref().unwrap().contains("nv::op::add"));
    let bundled = analysis.bundled_source(file).unwrap();
    assert_eq!(bundled.module, "num");
    assert_eq!(bundled.relative_path, "src/num.nv");
    assert!(bundled.development_path.ends_with("nv/src/num.nv"));
    assert_eq!(&bundled.text[symbol.definition], "add");
}

#[test]
fn operation_blocks_allow_overloads_and_reject_duplicate_signatures() {
    let source = "
operation resize;
struct Image { width: Int }
impl resize for Image {
    fn resize(self, width pixels: Int = 600) -> Image { Image(width: pixels) }
    fn resize(self, width other: Int = 800) -> Image { Image(width: other) }
    fn resize(self, square size: Int) -> Image { Image(width: size) }
}
fn thumbnail(_ image: Image) -> Image { image |> resize(square: 25) }
";
    let diagnostics = crate::test_support::diagnostics(source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Code::DuplicateDeclaration);
}

#[test]
fn a_provider_conflict_has_safe_pipeline_quick_fixes() {
    use std::path::Path;

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/workspaces/resize")
        .canonicalize()
        .unwrap();
    let app = workspace.join("packages/app");
    let main = app.join("src/main.nv");
    let mut files = crate::test_support::read_tree(&workspace);
    let tail = indoc! {r#"

        fn undecided(_ image: Pixels::Image) -> Pixels::Image { image |> resize(width: 800) }"#};
    let source = files.get_mut(&main).unwrap();
    let start = source.len() + tail.find("resize").unwrap();
    source.push_str(tail);
    let source = source.clone();
    let analyzed = crate::test_support::Analyzed::tree(&files, &app);
    let analysis = analyzed.analysis();
    let file = analyzed.file("app/src/main.nv");
    assert_eq!(analysis.diagnostics(file).len(), 1);
    assert_eq!(analysis.diagnostics(file)[0].code, Code::AmbiguousCall);
    let fixes = analysis.call_fixes(file, start..start + "resize".len());
    assert_eq!(
        fixes
            .iter()
            .map(|fix| fix.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Pixels::resize",
            "Press::resize",
            "the default dpi",
            "the default height"
        ]
    );
    for fix in fixes {
        let mut edited = source.clone();
        for (range, edit) in fix.edits.into_iter().rev() {
            edited.replace_range(range, &edit);
        }
        let mut files = files.clone();
        files.insert(main.clone(), edited);
        let updated = crate::test_support::Analyzed::tree(&files, &app);
        let diagnostics = updated.analysis().diagnostics(file);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
}

#[test]
fn bundled_types_outside_the_prelude_are_imported_or_qualified() {
    let source = "#![scope::import(nv::text, types: [Utf8Error])]
#![scope::import(nv::fs, as: files)]
fn name(_ value: Utf8Error, at path: files::Path) -> nv::text::Utf8Error { value }
";
    assert_eq!(codes(source), [] as [&str; 0]);
    assert_eq!(
        codes("fn name(_ value: Utf8Error) -> Path { value }"),
        [Code::UnknownType, Code::UnknownType]
    );
    assert_eq!(
        codes(indoc! {r#"
            #![scope::import(nv::text, types: [Utf8Error])]
            struct Utf8Error { value: Int }"#}),
        [Code::ImportConflict]
    );
    assert_eq!(
        codes("#![scope::import(nv::text, types: [Missing])]"),
        [Code::UnknownMember]
    );
}

#[test]
fn bundled_types_compare_by_primitive_not_spelling() {
    let source = "#![scope::import(nv::num, as: numbers)]
fn wide(_ value: Int64) -> numbers::Int64 { value }
fn narrow(_ value: Int) -> Int { wide(value) }
fn qualified(_ value: nv::num::Int) -> Int64 { narrow(value) }
fn shown() -> Int { qualified(1) }
";
    assert_eq!(codes(source), [] as [&str; 0]);
    let mismatch = "fn wide(_ value: Int64) -> Bool { value }";
    let diagnostics = crate::test_support::diagnostics(mismatch);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].message.contains("`Int`") && diagnostics[0].message.contains("`Bool`"),
        "types display by their bundled names: {}",
        diagnostics[0].message
    );
}

#[test]
fn a_struct_shadows_a_prelude_type_with_a_warning() {
    let source = "struct Option {
    value: Int,
}
fn make(_ value: Option) -> Int { value.value }
fn build() -> Option { Option(value: 1) }
fn bundled(_ value: nv::outcome::Option<Int>) -> nv::outcome::Option<Int> { value }
";
    let diagnostics = crate::test_support::diagnostics(source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Code::ShadowsPrelude);
    assert!(diagnostics[0].is_warning());
    assert_eq!(&source[diagnostics[0].span.clone()], "Option");
    assert!(diagnostics[0].message.contains("`nv::outcome::Option`"));

    let analyzed = crate::test_support::Analyzed::source(source);
    let analysis = analyzed.analysis();
    let file = crate::FileId::new(0);
    let (_, local) = analysis
        .symbol_at(file, source.find("_ value: Option").unwrap() + 9)
        .unwrap();
    assert_eq!(local.kind, crate::SymbolKind::Struct);
    assert_eq!(
        local.origin.as_deref(),
        Some("Shadows `nv::outcome::Option` from the prelude")
    );
    let (_, bundled) = analysis
        .symbol_at(file, source.find("nv::outcome::Option").unwrap() + 14)
        .unwrap();
    assert_eq!(bundled.kind, crate::SymbolKind::Enum);
}

#[test]
fn a_struct_can_shadow_a_non_generic_prelude_type() {
    let source = "struct Int { flag: Bool }
fn flag(_ value: Int) -> Bool { value.flag }
fn count() -> nv::num::Int { 1 }
";
    assert_eq!(codes(source), [Code::ShadowsPrelude]);
}

#[test]
fn callables_shadow_prelude_members_with_a_warning() {
    let source = "fn add(_ left: String, _ right: String) -> String { left }
fn joined() -> String { add(\"a\", \"b\") }
fn sum() -> Int { nv::op::add(1, 2) }
";
    assert_eq!(codes(source), [Code::ShadowsPrelude]);
    assert_eq!(
        codes(indoc! {r#"
                fn sum() -> Int { add(1, 2) }
                fn add(_ text: String) -> String { text }"#}),
        [Code::ArgumentCount, Code::ShadowsPrelude]
    );
    assert_eq!(codes("operation throw;"), [Code::ShadowsPrelude]);
}

#[test]
fn explicit_imports_rank_above_the_prelude() {
    assert_eq!(
        codes("#![scope::import(nv::core, types: [Bool])]"),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(indoc! {r#"
            #![scope::import(nv::op, members: [add])]
            fn sum() -> Int { add(1, 2) }"#}),
        [] as [&str; 0]
    );
}

#[test]
fn the_nv_root_is_reserved() {
    let source = "#![scope::import(nv::text, as: nv)]
fn size() -> nv::num::Int { 1 }
";
    assert_eq!(codes(source), [Code::ReservedName]);
}

#[test]
fn constructs_qualified_enum_variants() {
    let types = indoc! {r#"
        pub enum Color {
            Red,
            Green,
            Blue,
        }

        pub enum Slot<T> {
            Empty,
            Filled(T),
        }

        pub enum Event {
            Moved { x: Int, y: Int },
        }
    "#};
    let ok = [
        "fn paint() -> Color { Color::Blue }",
        "fn occupied() -> Slot<Int> { Slot::Filled(7) }",
        "fn vacant() -> Slot<Int> { Slot::Empty }",
        "fn step() -> Event { Event::Moved(x: 0, y: 1) }",
        "fn inferred() -> Slot<Int> { let value = Slot::Filled(7); value }",
        "fn explicit() -> Slot<String> { Slot::Filled<String>(\"snow\") }",
    ];
    for body in ok {
        let source = format!("{types}\n{body}\n");
        assert_eq!(codes(&source), [] as [&str; 0], "{body}");
    }
    let errors = [
        (
            "fn missing() -> Event { Event::Moved(x: 0) }",
            Code::MissingField,
        ),
        (
            "fn unknown() -> Event { Event::Moved(x: 0, y: 1, z: 2) }",
            Code::UnknownField,
        ),
        (
            "fn unlabeled() -> Event { Event::Moved(0, 1) }",
            Code::UnlabeledField,
        ),
        (
            "fn payload() -> Event { Event::Moved(x: 0, y: true) }",
            Code::ArgumentType,
        ),
        (
            "fn variant() -> Color { Color::Orange }",
            Code::UnknownVariant,
        ),
        ("fn parens() -> Color { Color::Blue() }", Code::NoMatch),
        (
            "fn empty() -> Slot<Int> { let nickname = Slot::Empty; nickname }",
            Code::CannotInferTypeArgument,
        ),
        (
            "fn filled() -> Slot<Int> { Slot::Filled(true) }",
            Code::ArgumentType,
        ),
    ];
    for (body, expected) in errors {
        let source = format!("{types}\n{body}\n");
        assert_eq!(codes(&source), [expected], "{body}");
    }
}

#[test]
fn hover_focuses_enum_variants_on_the_variant() {
    let source = indoc! {r#"
        pub enum Mood {
            /// Content and calm.
            Calm,
            /// Energetic and loud.
            Loud,
        }

        fn quiet() -> Mood { Mood::Calm }
        fn loud() -> Mood { .Loud }
    "#};
    let analyzed = crate::test_support::Analyzed::source(source);
    assert!(
        analyzed.diagnostics().is_empty(),
        "{:?}",
        analyzed.diagnostics()
    );
    let analysis = analyzed.analysis();
    let file = crate::FileId::new(0);
    let symbol = |offset: usize| analysis.symbol_at(file, offset).unwrap().1;

    let qualified = source.find("Mood::Calm").unwrap();
    let owner = symbol(qualified);
    assert!(
        owner.signature.contains("pub enum Mood"),
        "{}",
        owner.signature
    );
    assert_eq!(owner.documentation, None);
    let variant = symbol(qualified + "Mood::".len());
    assert_eq!(variant.signature, "Mood::Calm");
    assert_eq!(variant.documentation.as_deref(), Some("Content and calm."));
    assert_eq!(&source[variant.definition.clone()], "Calm");

    let shorthand = symbol(source.find(".Loud").unwrap() + 1);
    assert_eq!(shorthand.signature, "Mood::Loud");
    assert_eq!(
        shorthand.documentation.as_deref(),
        Some("Energetic and loud.")
    );
    assert_eq!(&source[shorthand.definition.clone()], "Loud");
}

#[test]
fn constructs_contextual_variant_shorthand() {
    let types = indoc! {r#"
        pub enum Slot<T> {
            Empty,
            Filled(T),
        }

        pub enum Event {
            Moved { x: Int, y: Int },
        }
    "#};
    let ok = [
        "fn vacant() -> Slot<Int> { .Empty }",
        "fn occupied() -> Slot<Int> { .Filled(7) }",
        "fn step() -> Event { .Moved(x: 0, y: 1) }",
        "fn named(_ nickname: Slot<String>) -> Slot<String> { nickname }",
        "fn example() -> Slot<String> { let nickname: Slot<String> = .Empty; nickname }",
        "fn pass(_ nickname: Slot<String>) -> Slot<String> { nickname }\nfn example() -> Slot<String> { pass(.Filled(\"snow\")) }",
        "fn boom() -> Int throws Slot<Int> { throw<Slot<Int>>(.Empty) }",
    ];
    for body in ok {
        let source = format!("{types}\n{body}\n");
        assert_eq!(codes(&source), [] as [&str; 0], "{body}");
    }
    let errors = [
        (
            "fn needs_annotation() -> Slot<Int> { let nickname = .Empty; nickname }",
            Code::CannotInferVariant,
        ),
        ("fn missing() -> Slot<Int> { .Gone }", Code::UnknownVariant),
        (
            "fn payload() -> Slot<Int> { .Filled(true) }",
            Code::ArgumentType,
        ),
    ];
    for (body, expected) in errors {
        let source = format!("{types}\n{body}\n");
        assert_eq!(codes(&source), [expected], "{body}");
    }
    let source = format!("{types}\nfn occupied() -> Slot<Int> {{ .Filled(7) }}\n");
    let offset = source.find(".Filled").unwrap() + 1;
    let analyzed = crate::test_support::Analyzed::source(&source);
    let items = analyzed.completions(offset);
    let names: Vec<_> = items.iter().map(|item| item.name.as_ref()).collect();
    assert!(names.contains(&"Filled"), "{names:?}");
    assert!(names.contains(&"Empty"), "{names:?}");
}

#[test]
fn option_and_result_construct_as_prelude_enums() {
    let ok = [
        r#"fn some_name() -> Option<String> { .Some("snow") }"#,
        r#"fn anonymous() -> Option<String> { .None }"#,
        r#"fn inferred() -> Option<String> { let name = Option::Some("snow"); name }"#,
        r#"fn qualified_none() -> Option<String> { let nickname: Option<String> = Option::None; nickname }"#,
        r#"struct InvalidConfig { message: String }
fn saved(_ document: String) -> Result<String, InvalidConfig> { .Ok(document) }"#,
        r#"struct InvalidConfig { message: String }
fn rejected() -> Result<String, InvalidConfig> { .Err(InvalidConfig(message: "empty")) }"#,
    ];
    for body in ok {
        assert_eq!(codes(body), [] as [&str; 0], "{body}");
    }
    assert_eq!(
        codes("fn needs_annotation() -> Option<String> { let nickname = .None; nickname }"),
        [Code::CannotInferVariant]
    );
}

const OUTCOME: &str = r#"
#![scope::import(nv::op, members: [concat])]
struct MissingName {}
struct InvalidPort { value: Int }
struct InvalidConfig { message: String }
fn prefix_hello(_ name: String) -> String { "hello " |> concat(name) }
fn parse_port(_ value: Int) -> Int throws InvalidPort { value }
"#;

#[test]
fn option_and_result_methods_type_check() {
    let ok = [
        "fn display_name(_ nickname: Option<String>) -> String { nickname.unwrap_or(\"Anonymous\") }",
        "fn has_nickname(_ nickname: Option<String>) -> Bool { nickname.is_some() }",
        "fn missing(_ nickname: Option<String>) -> Bool { nickname.is_none() }",
        "fn greeting(_ nickname: Option<String>) -> Option<String> { nickname.map(prefix_hello) }",
        "fn require_name(_ nickname: Option<String>) -> String throws MissingName { nickname.or_throw(MissingName()) }",
        "fn port_or_throw(_ outcome: Result<Int, InvalidPort>) -> Int throws InvalidPort { outcome.or_throw() }",
        "fn qualified(_ nickname: Option<String>) -> String { Option::unwrap_or(nickname, \"Anonymous\") }",
        "fn parse_optional(_ value: Option<Int>) -> Option<Int> throws InvalidPort { value.map(parse_port) }",
        "fn mapped(_ outcome: Result<Int, InvalidPort>) -> Result<String, InvalidPort> { outcome.map(prefix_from_int) }\nfn prefix_from_int(_ value: Int) -> String { \"n\" }",
        "fn rewritten(_ outcome: Result<Int, InvalidPort>) -> Result<Int, InvalidConfig> { outcome.map_err(as_config) }\nfn as_config(_ error: InvalidPort) -> InvalidConfig { InvalidConfig(message: \"port\") }",
    ];
    for body in ok {
        let source = format!("{OUTCOME}\n{body}\n");
        assert_eq!(codes(&source), [] as [&str; 0], "{body}");
    }
    let analyzed = crate::test_support::Analyzed::source(&formatdoc! {r#"
        {OUTCOME}
        fn parse_optional(_ value: Option<Int>) -> Option<Int> {{
            value.map(parse_port)
        }}
    "#});
    let labels: Vec<_> = analyzed
        .analysis()
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|throws| throws.label.as_str())
        .collect();
    assert!(labels.contains(&"throws InvalidPort"), "{labels:?}");
}

const PARSE: &str = r#"
struct ParseFailed { input: String }
fn parse_int(_ input: String) -> Int throws ParseFailed {
    throw(ParseFailed(input: input))
}
"#;

#[test]
fn try_materializes_a_result_and_removes_throws() {
    assert_eq!(
        codes(&formatdoc! {r#"
            {PARSE}
            fn collected(_ input: String) -> Result<Int, ParseFailed> {{
                try(parse_int(input))
            }}
        "#}),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {PARSE}
            fn block(_ input: String) -> Result<Int, ParseFailed> {{
                try {{ parse_int(input) }}
            }}
        "#}),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {PARSE}
            fn parsed_again(_ input: String) -> Int throws ParseFailed {{
                try(parse_int(input)).or_throw()
            }}
        "#}),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {PARSE}
            fn port_or_zero(_ input: String) -> Int {{
                try(parse_int(input)).unwrap_or(0)
            }}
        "#}),
        [] as [&str; 0]
    );
    let analyzed = crate::test_support::Analyzed::source(&formatdoc! {r#"
        {PARSE}
        fn collected(_ input: String) -> Result<Int, ParseFailed> {{
            try(parse_int(input))
        }}
        fn parsed(_ input: String) -> Int throws ParseFailed {{
            parse_int(input)
        }}
        fn port_or_zero(_ input: String) -> Int {{
            try(parse_int(input)).unwrap_or(0)
        }}
    "#});
    let labels: Vec<_> = analyzed
        .analysis()
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|throws| throws.label.as_str())
        .collect();
    assert!(
        !labels.iter().any(|label| label.contains("ParseFailed")),
        "try should remove ParseFailed from collected and port_or_zero: {labels:?}"
    );
}

#[test]
fn report_methods_and_try_report_preserve_provenance() {
    let header = indoc! {r#"
        struct NotFound { path: String }
        struct StartupFailed { message: String }
        fn read_text(_ path: String) -> String throws NotFound {
            throw(NotFound(path: path))
        }
        fn as_startup(_ report: Report<NotFound>) -> Report<StartupFailed> {
            report
                .change_context(StartupFailed(message: "unable to start"))
                .attach("During application startup")
        }
    "#};
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn chained(_ report: Report<NotFound>) -> Report<StartupFailed> {{
                as_startup(report)
            }}
        "#}),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn start(_ path: String) -> String throws StartupFailed {{
                try_report(read_text(path)).map_err(as_startup).or_throw()
            }}
        "#}),
        [] as [&str; 0]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {header}
            fn reject(_ id: String) -> Never throws StartupFailed {{
                throw(Report::new(StartupFailed(message: "unknown id")).attach(id))
            }}
        "#}),
        [] as [&str; 0]
    );
    let analyzed = crate::test_support::Analyzed::source(&formatdoc! {r#"
        {header}
        fn start(_ path: String) -> String throws StartupFailed {{
            try_report(read_text(path)).map_err(as_startup).or_throw()
        }}
        fn collected(_ path: String) -> Result<String, Report<NotFound>> {{
            try_report(read_text(path))
        }}
    "#});
    assert!(
        analyzed
            .analysis()
            .diagnostics(crate::FileId::new(0))
            .is_empty()
    );
    let labels: Vec<_> = analyzed
        .analysis()
        .inferred_throws(crate::FileId::new(0))
        .iter()
        .map(|throws| throws.label.as_str())
        .collect();
    assert!(
        !labels.iter().any(|label| label.contains("NotFound")),
        "{labels:?}"
    );
}

const USER: &str = "
struct User {
    name: String,
}

impl User {
    fn new(_ name: String) -> User {
        User(name: name)
    }

    fn display_name(self) -> String {
        self.name
    }
}

fn label(_ name: String) -> String {
    name
}
";

#[test]
fn inherent_methods_are_called_with_a_dot_or_on_the_type() {
    assert!(
        codes(&formatdoc! {r#"
            {USER}
            fn show(_ user: User) -> String {{
                user.display_name()
            }}
        "#})
        .is_empty()
    );
    assert!(
        codes(&formatdoc! {r#"
            {USER}
            fn show(_ user: User) -> String {{
                User::display_name(user)
            }}
        "#})
        .is_empty()
    );
    assert!(
        codes(&formatdoc! {r#"
            {USER}
            fn created() -> User {{
                User::new("snow")
            }}
        "#})
        .is_empty()
    );
}

#[test]
fn a_free_function_or_unknown_name_is_not_a_method() {
    assert_eq!(
        codes(&formatdoc! {r#"
            {USER}
            fn bad(_ user: User) -> String {{
                user.unknown()
            }}
        "#}),
        [Code::UnknownMethod]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {USER}
            fn bad(_ user: User) -> String {{
                user.label("guest")
            }}
        "#}),
        [Code::UnknownMethod]
    );
}

#[test]
fn a_field_is_not_called_and_a_method_is_not_a_field() {
    assert_eq!(
        codes(&formatdoc! {r#"
            {USER}
            fn bad(_ user: User) -> String {{
                user.name()
            }}
        "#}),
        [Code::NotCallable]
    );
    assert_eq!(
        codes(&formatdoc! {r#"
            {USER}
            fn bad(_ user: User) -> String {{
                user.display_name
            }}
        "#}),
        [Code::NotCallable]
    );
}

#[test]
fn a_method_without_call_parentheses_can_be_a_function_value() {
    assert!(
        codes(&formatdoc! {r#"
            {USER}
            fn stored(_ user: User) -> String {{
                let shown: fn(_ self: User) -> String = user.display_name;
                shown(user)
            }}
        "#})
        .is_empty()
    );
}

const SLOT: &str = "
enum Slot {
    Empty,
    Filled,
}

impl Slot {
    fn is_empty(self) -> Bool {
        true
    }
}
";

#[test]
fn inherent_methods_are_called_on_enums() {
    assert!(
        codes(&formatdoc! {r#"
            {SLOT}
            fn check(_ slot: Slot) -> Bool {{
                slot.is_empty()
            }}
        "#})
        .is_empty()
    );
    assert!(
        codes(&formatdoc! {r#"
            {SLOT}
            fn check(_ slot: Slot) -> Bool {{
                Slot::is_empty(slot)
            }}
        "#})
        .is_empty()
    );
}

#[test]
fn type_aliases_have_declaration_and_use_symbols() {
    let source = indoc! {"
        type Errors = Int | String;

        fn fail() -> Int throws Errors {
            1
        }
    "};
    let analyzed = crate::test_support::Analyzed::source(source);
    let file = crate::FileId::new(0);
    let declaration = analyzed
        .analysis()
        .symbol_at(file, source.find("Errors").unwrap())
        .expect("declaration");
    assert_eq!(declaration.1.kind, crate::SymbolKind::TypeAlias);
    assert_eq!(declaration.1.signature, "type Errors = Int | String");
    let use_site = analyzed
        .analysis()
        .symbol_at(file, source.rfind("Errors").unwrap())
        .expect("use");
    assert_eq!(use_site.1.kind, crate::SymbolKind::TypeAlias);
    assert_eq!(use_site.1.signature, "type Errors = Int | String");
    assert_eq!(use_site.1.definition, declaration.1.definition);
}

#[test]
fn a_parameter_type_owner_supplies_its_interpolate_overload() {
    use std::path::Path;

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/workspaces/money")
        .canonicalize()
        .unwrap();
    let app = workspace.join("packages/app");
    let files = crate::test_support::read_tree(&workspace);
    let analyzed = crate::test_support::Analyzed::tree(&files, &app);
    let file = analyzed.file("app/src/main.nv");
    let diagnostics = analyzed.analysis().diagnostics(file);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn the_end_to_end_strings_workspace_checks() {
    use std::path::Path;

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/workspaces/invoices")
        .canonicalize()
        .unwrap();
    let billing = workspace.join("packages/billing");
    let files = crate::test_support::read_tree(&workspace);
    let analyzed = crate::test_support::Analyzed::tree(&files, &billing);
    for name in ["billing/src/invoice.nv", "billing/src/money.nv"] {
        let file = analyzed.file(name);
        let diagnostics = analyzed.analysis().diagnostics(file);
        assert!(diagnostics.is_empty(), "{name}: {diagnostics:?}");
    }
}
