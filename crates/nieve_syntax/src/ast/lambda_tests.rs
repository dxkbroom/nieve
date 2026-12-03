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

#[test]
fn lowers_implicit_parameter_block_and_parenthesized_call() {
    let parenthesized = tail(indoc! {"
        function demo() -> Int { users.filter({ $0.active }) }
    "});
    let trailing = tail(indoc! {"
        function demo() -> Int { users.filter { $0.active } }
    "});
    for call in [&parenthesized, &trailing] {
        let Expr::Call {
            callee, arguments, ..
        } = call
        else {
            panic!("{call:?}");
        };
        let Some(Expr::Field { name, .. }) = callee.as_deref() else {
            panic!("{callee:?}");
        };
        assert_eq!(name.text, Name::new("filter"));
        assert_eq!(arguments.len(), 1);
        let Some(Expr::Block(block)) = arguments[0].value.as_ref() else {
            panic!("{:?}", arguments[0]);
        };
        let Some(Expr::Field {
            base, name: field, ..
        }) = block.tail.as_ref()
        else {
            panic!("{:?}", block.tail);
        };
        assert_eq!(field.text, Name::new("active"));
        assert!(matches!(
            base.as_ref(),
            Expr::Dollar {
                kind: DollarKind::Implicit(0),
                ..
            }
        ));
    }
}

#[test]
fn lowers_explicit_lambda_and_nested_trailing_calls() {
    let lambda = tail(indoc! {"
        function demo() -> Int { { a, b -> subtract(a, b) } }
    "});
    let Expr::Lambda {
        parameters, body, ..
    } = lambda
    else {
        panic!("{lambda:?}");
    };
    assert_eq!(parameters.len(), 2);
    assert_eq!(
        parameters[0].binding.as_ref().map(|name| name.text),
        Some(Name::new("a"))
    );
    assert_eq!(
        parameters[1].binding.as_ref().map(|name| name.text),
        Some(Name::new("b"))
    );
    assert!(matches!(body.tail, Some(Expr::Call { .. })));

    let nested = tail(indoc! {"
        function demo() -> Int { outer { inner { $0 } } }
    "});
    let Expr::Call { arguments, .. } = nested else {
        panic!("{nested:?}");
    };
    let Some(Expr::Block(outer)) = arguments[0].value.as_ref() else {
        panic!("{:?}", arguments[0]);
    };
    let Some(Expr::Call {
        arguments: inner_args,
        ..
    }) = outer.tail.as_ref()
    else {
        panic!("{:?}", outer.tail);
    };
    let Some(Expr::Block(inner)) = inner_args[0].value.as_ref() else {
        panic!("{:?}", inner_args[0]);
    };
    assert!(matches!(
        inner.tail,
        Some(Expr::Dollar {
            kind: DollarKind::Implicit(0),
            ..
        })
    ));
}

#[test]
fn lowers_dollar_family_tokens_and_mixed_header() {
    let hole = tail("function demo() -> Int { $ }");
    let topic = tail("function demo() -> Int { $$ }");
    let implicit = tail("function demo() -> Int { $12 }");
    assert!(matches!(
        hole,
        Expr::Dollar {
            kind: DollarKind::Hole,
            ..
        }
    ));
    assert!(matches!(
        topic,
        Expr::Dollar {
            kind: DollarKind::Topic,
            ..
        }
    ));
    assert!(matches!(
        implicit,
        Expr::Dollar {
            kind: DollarKind::Implicit(12),
            ..
        }
    ));

    let mixed = tail(indoc! {"
        function demo() -> Int { { a -> $0 } }
    "});
    let Expr::Lambda {
        parameters, body, ..
    } = mixed
    else {
        panic!("{mixed:?}");
    };
    assert_eq!(parameters.len(), 1);
    assert!(matches!(
        body.tail,
        Some(Expr::Dollar {
            kind: DollarKind::Implicit(0),
            ..
        })
    ));
}

#[test]
fn if_conditions_keep_then_blocks() {
    let ready = tail("function demo() -> Int { if ready { 1 } else { 0 } }");
    let Expr::If { condition, .. } = ready else {
        panic!("{ready:?}");
    };
    let Expr::Name(name) = condition.as_ref() else {
        panic!("{condition:?}");
    };
    assert_eq!(name.text, Name::new("ready"));

    let call = tail("function demo() -> Int { if check() { 2 } }");
    let Expr::If { condition, .. } = call else {
        panic!("{call:?}");
    };
    assert!(matches!(condition.as_ref(), Expr::Call { .. }));
}

#[test]
fn paren_call_with_trailing_lambda_flattens_arguments() {
    let call = tail("function demo() -> Int { foo(1) { $0 } }");
    let Expr::Call {
        callee, arguments, ..
    } = call
    else {
        panic!("{call:?}");
    };
    let Some(Expr::Name(name)) = callee.as_deref() else {
        panic!("{callee:?}");
    };
    assert_eq!(name.text, Name::new("foo"));
    assert_eq!(arguments.len(), 2);
    assert!(matches!(arguments[0].value, Some(Expr::Integer(_))));
    assert!(matches!(arguments[1].value, Some(Expr::Block(_))));
}

#[test]
fn highlights_lambda_parameters_and_dollar_tokens() {
    let source = indoc! {"
        function demo() -> Int { users.filter { $0 }; { a -> $ }; $$ }
    "};
    let parsed = parse_ok(source);
    let highlights = parsed.highlights(source);
    let has = |needle: &str, kind: HighlightKind| {
        let start = source.find(needle).unwrap();
        highlights
            .iter()
            .any(|highlight| highlight.span.start == start && highlight.kind == kind)
    };
    assert!(has("$0", HighlightKind::Parameter));
    let parameter_a = source.find("{ a ->").unwrap() + 2;
    assert!(highlights.iter().any(|highlight| {
        highlight.span.start == parameter_a && highlight.kind == HighlightKind::Parameter
    }));
}

#[test]
fn recovers_an_unclosed_trailing_lambda() {
    let source = indoc! {"
        function demo() -> Int { users.filter { $0
    "};
    let parsed = parse(source).unwrap();
    assert!(parsed.root().has_error());
    assert!(!parsed.syntax_diagnostics().is_empty());
    let ast = parsed.ast(source);
    assert_eq!(ast.functions.len(), 1);
}

#[test]
fn incremental_reparse_inside_a_trailing_lambda() {
    let source = indoc! {"
        function demo() -> Int { users.filter { $0 } }
    "};
    let parsed = parse_ok(source);
    let start = source.find("$0").unwrap();
    let replacement = "$1";
    let updated = source.replacen("$0", replacement, 1);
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
        Expr::Call { arguments, .. } => {
            let Some(Expr::Block(block)) = arguments[0].value.as_ref() else {
                panic!("{:?}", arguments[0]);
            };
            assert!(matches!(
                block.tail,
                Some(Expr::Dollar {
                    kind: DollarKind::Implicit(1),
                    ..
                })
            ));
        }
        other => panic!("{other:?}"),
    }
}
