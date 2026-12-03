use super::Expr;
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

#[test]
fn lowers_composition_chains_and_partial_stages() {
    let chain =
        tail("function demo() -> Int { trim >> lowercase >> replace($, \"-\", with: \"_\") }");
    let Expr::Compose { left, stage, .. } = chain else {
        panic!("{chain:?}");
    };
    assert!(matches!(stage.as_ref(), Expr::PartialApply { .. }));
    let Expr::Compose { stage, .. } = left.as_ref() else {
        panic!("{left:?}");
    };
    let Expr::Name(name) = stage.as_ref() else {
        panic!("{stage:?}");
    };
    assert_eq!(name.text.as_str(), "lowercase");

    let call = tail("function demo() -> Int { create_normalizer(config) >> trim }");
    let Expr::Compose { left, stage, .. } = call else {
        panic!("{call:?}");
    };
    assert!(matches!(left.as_ref(), Expr::Call { .. }));
    assert!(matches!(stage.as_ref(), Expr::Name(_)));
}

#[test]
fn highlights_composition_stages() {
    let source = indoc! {"
        function demo() -> Int { trim >> lowercase }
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
    assert!(has("lowercase", HighlightKind::Function));
}
