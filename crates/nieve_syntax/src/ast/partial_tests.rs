use super::{DollarKind, Expr, Name};
use crate::parse;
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

fn hole(expr: &Expr) -> bool {
    expr.is_partial_hole()
}

#[test]
fn lowers_calls_with_holes_to_partial_application() {
    let doubled = tail("function demo() -> Int { multiply($, 2) }");
    let Expr::PartialApply { arguments, .. } = doubled else {
        panic!("{doubled:?}");
    };
    assert_eq!(arguments.len(), 2);
    assert!(hole(arguments[0].value.as_ref().unwrap()));
    assert!(!hole(arguments[1].value.as_ref().unwrap()));

    let binary = tail("function demo() -> Int { multiply($, $) }");
    let Expr::PartialApply { arguments, .. } = binary else {
        panic!("{binary:?}");
    };
    assert_eq!(arguments.len(), 2);
    assert!(hole(arguments[0].value.as_ref().unwrap()));
    assert!(hole(arguments[1].value.as_ref().unwrap()));

    let labeled = tail("function demo() -> Int { connect(host: \"localhost\", port: $) }");
    let Expr::PartialApply { arguments, .. } = labeled else {
        panic!("{labeled:?}");
    };
    assert_eq!(arguments.len(), 2);
    assert_eq!(
        arguments[1].label.as_ref().map(|label| label.text),
        Some(Name::new("port"))
    );
    assert!(hole(arguments[1].value.as_ref().unwrap()));

    let invoke = tail("function demo() -> Int { multiply(1, 2) }");
    assert!(matches!(invoke, Expr::Call { .. }));

    let self_square = tail("function demo() -> Int { { multiply($0, $0) } }");
    let Expr::Block(block) = self_square else {
        panic!("{self_square:?}");
    };
    let Expr::Call { arguments, .. } = block.tail.as_ref().unwrap() else {
        panic!("{:?}", block.tail);
    };
    assert!(matches!(
        arguments[0].value,
        Some(Expr::Dollar {
            kind: DollarKind::Implicit(0),
            ..
        })
    ));
}

#[test]
fn a_bare_hole_is_not_a_call() {
    let bare = tail("function demo() -> Int { $ }");
    assert!(matches!(
        bare,
        Expr::Dollar {
            kind: DollarKind::Hole,
            ..
        }
    ));
}

#[test]
fn incremental_reparse_inside_a_hole_argument() {
    let source = indoc! {"
        function demo() -> Int { multiply($, 2) }
    "};
    let parsed = parse_ok(source);
    let start = source.find('$').unwrap();
    let replacement = "3";
    let updated = source.replacen('$', replacement, 1);
    let reparsed = parsed
        .reparse(source, start..start + 1, replacement, &updated)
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
        Expr::Call { arguments, .. } => {
            assert!(!arguments.iter().any(super::Argument::is_partial_hole));
        }
        other => panic!("{other:?}"),
    }
}
