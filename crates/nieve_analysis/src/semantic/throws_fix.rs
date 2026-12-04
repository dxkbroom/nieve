use std::ops::Range;

use crate::{
    ModuleAnalysis, ParsedSource,
    ast::{Function, SourceFile},
};

/// An edit that writes or omits a callable's `throws` clause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThrowsFix {
    pub title: String,
    pub edits: Vec<(Range<usize>, String)>,
}

impl ModuleAnalysis {
    /// Explicit ↔ inferred `throws` edits for callables overlapping `selection`.
    pub fn throws_fixes(
        &self,
        files: &[(&ParsedSource, &str)],
        file: crate::FileId,
        selection: Range<usize>,
    ) -> Vec<ThrowsFix> {
        let Some((parsed, source)) = files.get(file.index()).copied() else {
            return Vec::new();
        };
        let ast = parsed.ast(source);
        let inferred = self.inferred_throws(file);
        let mut fixes = Vec::new();
        for function in callables(&ast) {
            if !overlaps(&selection, &function.span) {
                continue;
            }
            let Some(body) = function.body.as_ref() else {
                continue;
            };
            if let Some(error_type) = function.error_type.as_ref() {
                let Some(span) = throws_clause_span(source, error_type.span.clone()) else {
                    continue;
                };
                let label = source[span.clone()].trim();
                fixes.push(ThrowsFix {
                    title: format!("Omit {label}"),
                    edits: vec![(span, String::new())],
                });
                continue;
            }
            let Some(hint) = inferred.iter().find(|hint| hint.offset == body.span.start) else {
                continue;
            };
            fixes.push(ThrowsFix {
                title: format!("Add {}", hint.label),
                edits: vec![insert_throws_before_body(source, body.span.start, &hint.label)],
            });
        }
        fixes
    }
}

/// Replace the whitespace before `{` with a spaced `throws` clause.
fn insert_throws_before_body(
    source: &str,
    body_start: usize,
    label: &str,
) -> (Range<usize>, String) {
    let before = &source[..body_start];
    let start = before
        .rfind(|ch: char| !ch.is_whitespace())
        .map(|index| index + 1)
        .unwrap_or(body_start);
    (start..body_start, format!(" {label} "))
}

fn callables(ast: &SourceFile) -> Vec<&Function> {
    let mut functions: Vec<_> = ast.functions.iter().collect();
    for item in &ast.inherent_impls {
        functions.extend(item.functions.iter());
    }
    for item in &ast.operation_impls {
        functions.extend(item.functions.iter());
    }
    for item in &ast.collection_impls {
        functions.push(&item.constructor);
    }
    functions
}

fn overlaps(selection: &Range<usize>, span: &Range<usize>) -> bool {
    selection.start <= span.end && span.start <= selection.end
}

/// The `throws` keyword, following whitespace, and the error type.
fn throws_clause_span(source: &str, error_type: Range<usize>) -> Option<Range<usize>> {
    let before = source.get(..error_type.start)?;
    let trimmed = before.trim_end();
    let throws_start = trimmed.len().checked_sub("throws".len())?;
    if &trimmed[throws_start..] != "throws" {
        return None;
    }
    if throws_start > 0 {
        let previous = trimmed.as_bytes()[throws_start - 1];
        if previous.is_ascii_alphanumeric() || previous == b'_' {
            return None;
        }
    }
    let start = before[..throws_start]
        .rfind(|ch: char| !ch.is_whitespace())
        .map(|index| index + 1)
        .unwrap_or(throws_start);
    Some(start..error_type.end)
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    fn titles(source: &str, needle: &str) -> Vec<String> {
        let offset = source.find(needle).unwrap();
        let analyzed = Analyzed::source(source);
        let sources = analyzed.sources();
        analyzed
            .analysis()
            .throws_fixes(&sources, crate::FileId::new(0), offset..offset)
            .into_iter()
            .map(|fix| fix.title)
            .collect()
    }

    fn apply(source: &str, needle: &str) -> String {
        let offset = source.find(needle).unwrap();
        let analyzed = Analyzed::source(source);
        let sources = analyzed.sources();
        let fixes = analyzed
            .analysis()
            .throws_fixes(&sources, crate::FileId::new(0), offset..offset);
        assert_eq!(fixes.len(), 1, "{fixes:?}");
        let mut updated = source.to_owned();
        for (range, text) in fixes[0].edits.iter().rev() {
            updated.replace_range(range.clone(), text);
        }
        updated
    }

    #[test]
    fn adds_inferred_throws_before_the_body() {
        let source = indoc! {"
            struct Failed {}

            function fail() -> Int {
                throw(Failed())
            }
        "};
        assert_eq!(titles(source, "fail"), ["Add throws Failed"]);
        assert_eq!(
            apply(source, "throw"),
            indoc! {"
                struct Failed {}

                function fail() -> Int throws Failed {
                    throw(Failed())
                }
            "}
        );
    }

    #[test]
    fn omits_an_explicit_throws_clause() {
        let source = indoc! {"
            struct Failed {}

            function fail() -> Int throws Failed {
                throw(Failed())
            }
        "};
        assert_eq!(titles(source, "throws"), ["Omit throws Failed"]);
        assert_eq!(
            apply(source, "throws"),
            indoc! {"
                struct Failed {}

                function fail() -> Int {
                    throw(Failed())
                }
            "}
        );
    }

    #[test]
    fn omits_throws_never() {
        let source = indoc! {"
            function quiet() -> Int throws Never {
                1
            }
        "};
        assert_eq!(titles(source, "Never"), ["Omit throws Never"]);
        assert!(titles(&apply(source, "Never"), "quiet").is_empty());
    }
}
