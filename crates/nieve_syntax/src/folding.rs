use std::ops::Range;

use tree_sitter::Node;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldKind {
    Comment,
    Region,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fold {
    pub span: Range<usize>,
    pub kind: FoldKind,
}

pub(super) fn collect(root: Node<'_>, source: &str) -> Vec<Fold> {
    let mut folds = Vec::new();
    let mut comments = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        match node.kind() {
            // A multiline string literal folds to its first line.
            "block" | "lambda_expression" | "parameter_list" | "argument_list" | "string"
            | "raw_string" => {
                push(node.byte_range(), FoldKind::Region, source, &mut folds);
            }
            "comment" | "doc_comment_line" => comments.push(node),
            _ => {}
        }
        let mut cursor = node.walk();
        pending.extend(node.named_children(&mut cursor));
    }

    comments.sort_by_key(|node| node.start_byte());
    let mut index = 0;
    while index < comments.len() {
        let start = comments[index].start_byte();
        let mut end = comments[index].end_byte();
        index += 1;
        while index < comments.len() {
            let next = comments[index];
            let between = source.get(end..next.start_byte()).unwrap_or_default();
            if between.matches('\n').count() != 1 {
                break;
            }
            end = next.end_byte();
            index += 1;
        }
        push(start..end, FoldKind::Comment, source, &mut folds);
    }

    folds.sort_by_key(|fold| (fold.span.start, fold.span.end));
    folds
}

fn push(span: Range<usize>, kind: FoldKind, source: &str, folds: &mut Vec<Fold>) {
    if source
        .get(span.clone())
        .is_some_and(|text| text.contains('\n'))
    {
        folds.push(Fold { span, kind });
    }
}

#[cfg(test)]
mod tests {
    use crate::{FoldKind, parse};

    #[test]
    fn folds_multiline_blocks_parameters_arguments_and_comment_runs() {
        let source = "\
function choose(
    first: Int,
    second: Int,
) -> Int {
    choose(
        first: 1,
        second: 2,
    )
}

// one
// two
";
        let parsed = parse(source).unwrap();
        let folds = parsed.folding_ranges(source);
        let texts: Vec<_> = folds
            .iter()
            .map(|fold| (&source[fold.span.clone()], fold.kind))
            .collect();
        assert!(
            texts
                .iter()
                .any(|(text, kind)| { *kind == FoldKind::Region && text.contains("first: Int") })
        );
        assert!(
            texts
                .iter()
                .any(|(text, kind)| { *kind == FoldKind::Region && text.contains("second: 2") })
        );
        assert!(
            texts
                .iter()
                .any(|(text, kind)| { *kind == FoldKind::Comment && text.contains("// one") })
        );
        assert!(texts.iter().all(|(text, _)| text.contains('\n')));
    }

    #[test]
    fn folds_a_multiline_string_literal() {
        let source = "const TEXT: String = \"\"\"\n    one\n    two\n    \"\"\";\n";
        let parsed = parse(source).unwrap();
        let folds = parsed.folding_ranges(source);
        assert!(
            folds
                .iter()
                .any(|fold| source[fold.span.clone()].starts_with("\"\"\"")),
            "{folds:?}"
        );
    }
}
