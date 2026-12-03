use super::{DollarKind, Expr, Name};
use crate::{HighlightKind, parse};
use indoc::indoc;

fn parse_ok(source: &str) -> crate::ParsedSource {
    let parsed = parse(source).unwrap();
    assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
    assert!(
        parsed.syntax_diagnostics().is_empty(),
        "{:?}",
        parsed.syntax_diagnostics()
    );
    parsed
}

fn tail(source: &str) -> Expr {
    parse_ok(source).ast(source).functions[0]
        .body
        .as_ref()
        .and_then(|body| body.tail.clone())
        .expect("function tail")
}

fn topic(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Dollar {
            kind: DollarKind::Topic,
            ..
        }
    )
}

#[test]
fn lowers_insertion_topic_method_and_bare_stages() {
    let inserted = tail("function demo() -> Int { value |> transform(a, b) }");
    let Expr::Pipeline { stage, .. } = inserted else {
        panic!("{inserted:?}");
    };
    let Expr::Call { arguments, .. } = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(arguments.len(), 3);
    assert!(topic(arguments[0].value.as_ref().unwrap()));

    let explicit = tail("function demo() -> Int { value |> transform(a, $$, b) }");
    let Expr::Pipeline { stage, .. } = explicit else {
        panic!("{explicit:?}");
    };
    let Expr::Call { arguments, .. } = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(arguments.len(), 3);
    assert!(topic(arguments[1].value.as_ref().unwrap()));
    assert!(!topic(arguments[0].value.as_ref().unwrap()));

    let method = tail("function demo() -> Int { value |> $$.normalize() }");
    let Expr::Pipeline { stage, .. } = method else {
        panic!("{method:?}");
    };
    let Expr::Call {
        callee, arguments, ..
    } = stage.as_ref()
    else {
        panic!("{stage:?}");
    };
    assert!(arguments.is_empty());
    let Some(Expr::Field { base, name, .. }) = callee.as_deref() else {
        panic!("{callee:?}");
    };
    assert_eq!(name.text, Name::new("normalize"));
    assert!(topic(base));

    let field = tail("function demo() -> Int { value |> $$.name }");
    let Expr::Pipeline { stage, .. } = field else {
        panic!("{field:?}");
    };
    let Expr::Field { base, name, .. } = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(name.text, Name::new("name"));
    assert!(topic(base));

    let bare = tail("function demo() -> Int { input |> trim |> lowercase }");
    let Expr::Pipeline { left, stage, .. } = bare else {
        panic!("{bare:?}");
    };
    let Expr::Name(name) = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(name.text, Name::new("lowercase"));
    let Expr::Pipeline { stage, .. } = left.as_ref() else {
        panic!("{left:?}");
    };
    let Expr::Name(name) = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(name.text, Name::new("trim"));

    let nested_topic = tail("function demo() -> Int { load_user() |> compare($$, $$) }");
    let Expr::Pipeline { stage, .. } = nested_topic else {
        panic!("{nested_topic:?}");
    };
    let Expr::Call { arguments, .. } = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(arguments.len(), 2);
    assert!(topic(arguments[0].value.as_ref().unwrap()));
    assert!(topic(arguments[1].value.as_ref().unwrap()));
}

#[test]
fn lowers_trailing_lambda_and_method_pipeline_stages() {
    let lexical = tail("function demo() -> Int { users |> filter { $0.active } }");
    let Expr::Pipeline { stage, .. } = lexical else {
        panic!("{lexical:?}");
    };
    let Expr::Call {
        callee, arguments, ..
    } = stage.as_ref()
    else {
        panic!("{stage:?}");
    };
    let Some(Expr::Name(name)) = callee.as_deref() else {
        panic!("{callee:?}");
    };
    assert_eq!(name.text, Name::new("filter"));
    assert_eq!(arguments.len(), 2);
    assert!(topic(arguments[0].value.as_ref().unwrap()));
    assert!(matches!(arguments[1].value, Some(Expr::Block(_))));

    let method = tail("function demo() -> Int { users |> $$.filter { $0.active } }");
    let Expr::Pipeline { stage, .. } = method else {
        panic!("{method:?}");
    };
    let Expr::Call {
        callee, arguments, ..
    } = stage.as_ref()
    else {
        panic!("{stage:?}");
    };
    let Some(Expr::Field { base, name, .. }) = callee.as_deref() else {
        panic!("{callee:?}");
    };
    assert_eq!(name.text, Name::new("filter"));
    assert!(topic(base));
    assert_eq!(arguments.len(), 1);
}

#[test]
fn highlights_pipeline_topics_and_bare_stages() {
    let source = indoc! {"
        function demo() -> Int { input |> trim |> $$.name }
    "};
    let parsed = parse_ok(source);
    let highlights = parsed.highlights(source);
    let has = |needle: &str, kind: HighlightKind| {
        let start = source.find(needle).unwrap();
        highlights
            .iter()
            .any(|highlight| highlight.span.start == start && highlight.kind == kind)
    };
    assert!(has("trim", HighlightKind::Function));
}

#[test]
fn incremental_reparse_inside_a_pipeline_stage() {
    let source = indoc! {"
        function demo() -> Int { value |> transform(a, $$, b) }
    "};
    let parsed = parse_ok(source);
    let start = source.find("$$").unwrap();
    let replacement = "c";
    let updated = source.replacen("$$", replacement, 1);
    let reparsed = parsed
        .reparse(source, start..start + 2, replacement, &updated)
        .unwrap();
    let fresh = parse(&updated).unwrap();
    assert_eq!(reparsed.syntax_tree(), fresh.syntax_tree());
    match reparsed.ast(&updated).functions[0]
        .body
        .as_ref()
        .unwrap()
        .tail
        .as_ref()
        .unwrap()
    {
        Expr::Pipeline { stage, .. } => {
            let Expr::Call { arguments, .. } = stage.as_ref() else {
                panic!("{stage:?}");
            };
            assert_eq!(arguments.len(), 4);
            assert!(topic(arguments[0].value.as_ref().unwrap()));
        }
        other => panic!("{other:?}"),
    }
}
