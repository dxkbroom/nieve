use nieve_syntax::{Highlight, HighlightKind};

use crate::{Line, Role};

const SUPPORTED: &str = "code fences support only title=\"…\" and line-numbers";

#[derive(Default)]
struct Options<'a> {
    title: Option<&'a str>,
    line_numbers: bool,
}

pub(super) fn format(info: &str, code: &str) -> Result<Vec<Line>, String> {
    let (language, options) = parse(info)?;
    let title = options.title.unwrap_or(language);
    let highlights = if language == "nieve" {
        highlights(code)?
    } else {
        Vec::new()
    };
    let digits = if options.line_numbers {
        code.split_inclusive('\n').count().to_string().len()
    } else {
        0
    };
    let mut output = vec![Line::styled(&format!("  ┌ {title}"), Role::CodeTitle)];
    let mut offset = 0;
    for (index, line) in code.split_inclusive('\n').enumerate() {
        let source = line.trim_end_matches('\n');
        let mut rendered = Line::styled("  │ ", Role::Guide);
        if options.line_numbers {
            let number = format!("{:>digits$}", index + 1);
            rendered.push(&number, Some(Role::LineNumber), None);
            rendered.push(" │ ", Some(Role::Guide), None);
        }
        let mut consumed = 0;
        for highlight in highlights
            .iter()
            .take_while(|item| item.span.start < offset + source.len())
        {
            let start = highlight.span.start.saturating_sub(offset).max(consumed);
            let end = highlight.span.end.saturating_sub(offset).min(source.len());
            if start >= end {
                continue;
            }
            rendered.push(&source[consumed..start], Some(Role::Code), None);
            rendered.push(&source[start..end], Some(role(highlight.kind)), None);
            consumed = end;
        }
        rendered.push(&source[consumed..], Some(Role::Code), None);
        output.push(rendered);
        offset += line.len();
    }
    output.push(Line::styled("  └", Role::Guide));
    Ok(output)
}

fn parse(info: &str) -> Result<(&str, Options<'_>), String> {
    let info = info.trim();
    let language = info.split_whitespace().next().unwrap_or_default();
    let mut rest = info[language.len()..].trim_start();
    let mut options = Options::default();
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix("title=\"") {
            let end = tail.find('"').ok_or(SUPPORTED)?;
            options.title = Some(&tail[..end]);
            rest = tail[end + 1..].trim_start();
        } else if let Some(tail) = rest.strip_prefix("line-numbers") {
            if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
                return Err(SUPPORTED.into());
            }
            options.line_numbers = true;
            rest = tail.trim_start();
        } else {
            return Err(SUPPORTED.into());
        }
    }
    Ok((language, options))
}

fn highlights(code: &str) -> Result<Vec<Highlight>, String> {
    let parsed = nieve_syntax::parse(code)?;
    if has_top_level_item(&parsed) {
        return Ok(parsed.highlights(code));
    }
    // A reference fence can contain an expression rather than a whole source file.
    let prefix = "function example() -> Int {\n";
    let wrapped = format!("{prefix}{code}\n}}");
    Ok(nieve_syntax::parse(&wrapped)?
        .highlights(&wrapped)
        .into_iter()
        .filter_map(|item| {
            let start = item.span.start.checked_sub(prefix.len())?;
            let end = item.span.end.checked_sub(prefix.len())?;
            (end <= code.len()).then_some(Highlight {
                span: start..end,
                kind: item.kind,
            })
        })
        .collect())
}

fn has_top_level_item(parsed: &nieve_syntax::ParsedSource) -> bool {
    let root = parsed.root();
    root.named_children(&mut root.walk()).any(|node| {
        matches!(
            node.kind(),
            "inner_annotation"
                | "function_declaration"
                | "struct_declaration"
                | "enum_declaration"
                | "const_declaration"
                | "operation_declaration"
                | "impl_declaration"
                | "inherent_impl"
                | "type_declaration"
                | "trait_declaration"
                | "attribute_declaration"
        )
    })
}

fn role(kind: HighlightKind) -> Role {
    match kind {
        HighlightKind::Keyword => Role::Keyword,
        HighlightKind::Comment => Role::Comment,
        HighlightKind::Number => Role::Number,
        HighlightKind::String => Role::String,
        HighlightKind::Type => Role::Type,
        HighlightKind::Function => Role::Function,
        HighlightKind::Parameter => Role::Parameter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use indoc::indoc;

    fn text(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn recognizes_trait_declaration_and_impl_fences_as_top_level_items() {
        for source in [
            indoc! {r#"
                trait Drawable {
                    function draw(self) -> Unit;
                }
            "#},
            indoc! {r#"
                impl Drawable for Icon {
                    function draw(self) -> Unit { () }
                }
            "#},
            indoc! {r#"
                impl nv::op::add for Money {
                    function add(self, _ rhs: Money) -> Money { self }
                }
            "#},
        ] {
            let parsed = nieve_syntax::parse(source).unwrap();
            assert!(has_top_level_item(&parsed));
            assert!(!highlights(source).unwrap().is_empty());
        }
    }

    #[test]
    fn numbers_code_lines_in_a_right_aligned_gutter() {
        let lines = format(
            "nieve line-numbers title=\"sum.nv\"",
            indoc! {r#"
                function sum() -> Int {
                    1
                }
            "#},
        )
        .unwrap();
        assert_eq!(
            text(&lines),
            [
                "  ┌ sum.nv",
                "  │ 1 │ function sum() -> Int {",
                "  │ 2 │     1",
                "  │ 3 │ }",
                "  └",
            ]
        );
    }

    #[test]
    fn pads_line_numbers_to_the_widest_line() {
        let lines = format("text line-numbers", "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n").unwrap();
        assert_eq!(text(&lines)[1], "  │  1 │ a");
        assert_eq!(text(&lines)[10], "  │ 10 │ j");
    }

    #[test]
    fn omits_line_numbers_by_default() {
        let lines = format("nieve title=\"sum.nv\"", "1\n").unwrap();
        assert_eq!(text(&lines)[1], "  │ 1");
    }

    #[test]
    fn rejects_unknown_fence_options() {
        assert_eq!(format("nieve highlight", "1\n").unwrap_err(), SUPPORTED);
    }

    #[test]
    fn highlights_struct_fences_without_wrapping_them() {
        let source = indoc! {r#"
            struct UploadChunk {
                offset: Int,
                length: Int,
                var attempts_made: Int = 0,

                init(offset: Int, length: Int) {
                    Self { offset: offset, length: length }
                }
            }
        "#};
        let lines = format("nieve", source).unwrap();
        let joined = lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("struct UploadChunk"));

        let highlights = highlights(source).unwrap();
        let has = |needle: &str, kind: HighlightKind| {
            let start = source.find(needle).unwrap();
            highlights
                .iter()
                .any(|item| item.span.start == start && item.kind == kind)
        };
        assert!(has("struct", HighlightKind::Keyword));
        assert!(has("UploadChunk", HighlightKind::Type));
        assert!(has("init", HighlightKind::Keyword));
        assert!(has("Self", HighlightKind::Type));
        let param = source.find("init(offset").unwrap() + "init(".len();
        assert!(
            highlights
                .iter()
                .any(|item| { item.span.start == param && item.kind == HighlightKind::Parameter })
        );
        assert!(!has("UploadChunk", HighlightKind::Function));
    }

    #[test]
    fn still_wraps_expression_only_fences() {
        let highlights = highlights("choose(first: 1, second: 2)\n").unwrap();
        assert!(highlights.iter().any(|item| {
            item.kind == HighlightKind::Function
                && &"choose(first: 1, second: 2)\n"[item.span.clone()] == "choose"
        }));
        assert!(
            highlights
                .iter()
                .any(|item| item.kind == HighlightKind::Number)
        );
    }
}
