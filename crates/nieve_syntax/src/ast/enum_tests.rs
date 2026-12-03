use super::{EnumPayload, Name};
use crate::{HighlightKind, parse};
use indoc::indoc;

#[test]
fn lowers_unit_positional_and_named_variants() {
    let source = indoc! {"
        pub enum Slot<T> {
            Empty,
            Filled(T),
            Moved { x: Int, y: Int },
        }
    "};
    let parsed = parse(source).unwrap();
    assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
    let file = parsed.ast(source);
    assert_eq!(file.enums.len(), 1);
    let enumeration = &file.enums[0];
    assert!(enumeration.public);
    assert_eq!(
        enumeration.name.as_ref().map(|name| name.text),
        Some(Name::new("Slot"))
    );
    assert_eq!(
        enumeration
            .type_parameters
            .iter()
            .map(|parameter| parameter.text)
            .collect::<Vec<_>>(),
        vec![Name::new("T")]
    );
    assert_eq!(enumeration.variants.len(), 3);
    assert_eq!(
        enumeration.variants[0].name.as_ref().map(|name| name.text),
        Some(Name::new("Empty"))
    );
    assert_eq!(enumeration.variants[0].payload, EnumPayload::Unit);
    match &enumeration.variants[1].payload {
        EnumPayload::Positional(Some(ty)) => {
            assert_eq!(ty.named().unwrap().0.text, Name::new("T"))
        }
        payload => panic!("{payload:?}"),
    }
    match &enumeration.variants[2].payload {
        EnumPayload::Named(fields) => {
            assert_eq!(fields.len(), 2);
            assert_eq!(
                fields[0].name.as_ref().map(|name| name.text),
                Some(Name::new("x"))
            );
            assert_eq!(
                fields[0]
                    .ty
                    .as_ref()
                    .and_then(|ty| ty.named())
                    .map(|(name, _)| name.text),
                Some(Name::new("Int"))
            );
            assert_eq!(
                fields[1].name.as_ref().map(|name| name.text),
                Some(Name::new("y"))
            );
        }
        payload => panic!("{payload:?}"),
    }
}

#[test]
fn lowers_a_unit_variant_without_parentheses() {
    let source = indoc! {"
        enum Color { Red, Green, Blue, }

        function paint() -> Color { Color::Blue }
    "};
    let parsed = parse(source).unwrap();
    assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
    let paint = &parsed.ast(source).functions[0];
    let Some(super::Expr::Name(name)) = paint.body.as_ref().and_then(|body| body.tail.as_ref())
    else {
        panic!("{:?}", paint.body);
    };
    assert_eq!(name.text, Name::new("Color::Blue"));
}

#[test]
fn lowers_a_leading_dot_variant() {
    let source = indoc! {"
        enum Slot<T> { Empty, Filled(T), }

        function occupied() -> Slot<Int> { .Filled(7) }
    "};
    let parsed = parse(source).unwrap();
    assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
    let occupied = &parsed.ast(source).functions[0];
    let Some(super::Expr::VariantShorthand {
        name, arguments, ..
    }) = occupied.body.as_ref().and_then(|body| body.tail.as_ref())
    else {
        panic!("{:?}", occupied.body);
    };
    assert_eq!(name.text, Name::new("Filled"));
    assert_eq!(arguments.as_ref().map(Vec::len), Some(1));
}

#[test]
fn trailing_comma_after_the_last_variant_is_valid() {
    let source = "enum Color { Red, Green, Blue, }\n";
    let parsed = parse(source).unwrap();
    assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
    assert_eq!(parsed.ast(source).enums[0].variants.len(), 3);
}

#[test]
fn highlights_enum_keyword_name_and_variants() {
    let source = "enum Color { Red, Filled(Int) }\n";
    let parsed = parse(source).unwrap();
    let highlights = parsed.highlights(source);
    let of_kind = |kind: HighlightKind| -> Vec<&str> {
        highlights
            .iter()
            .filter(|highlight| {
                std::mem::discriminant(&highlight.kind) == std::mem::discriminant(&kind)
            })
            .filter_map(|highlight| source.get(highlight.span.clone()))
            .collect()
    };
    assert!(of_kind(HighlightKind::Keyword).contains(&"enum"));
    let types = of_kind(HighlightKind::Type);
    assert!(types.contains(&"Color"));
    assert!(types.contains(&"Red"));
    assert!(types.contains(&"Filled"));
    assert!(types.contains(&"Int"));
}

#[test]
fn incremental_reparse_of_a_neighboring_function_keeps_the_enum() {
    let source = indoc! {"
        enum Color { Red, Green }

        function favorite() -> Int { 1 }
    "};
    let parsed = parse(source).unwrap();
    let start = source.find('1').unwrap();
    let updated = source.replacen('1', "2", 1);
    let reparsed = parsed
        .reparse(source, start..start + 1, "2", &updated)
        .unwrap();
    let fresh = parse(&updated).unwrap();
    assert_eq!(reparsed.syntax_tree(), fresh.syntax_tree());
    assert_eq!(reparsed.ast(&updated).enums.len(), 1);
    assert_eq!(reparsed.ast(&updated).functions.len(), 1);
}
