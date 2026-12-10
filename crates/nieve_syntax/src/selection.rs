use std::ops::Range;

use tree_sitter::Node;

pub(super) fn ranges(root: Node<'_>, offset: usize) -> Vec<Range<usize>> {
    let end = root.end_byte();
    if end == 0 {
        return Vec::new();
    }
    let start = offset.min(end.saturating_sub(1));
    let finish = start.saturating_add(1).min(end);
    let Some(mut node) = root.descendant_for_byte_range(start, finish) else {
        return Vec::new();
    };

    let mut ranges = Vec::new();
    loop {
        let span = node.byte_range();
        if !span.is_empty() && ranges.last() != Some(&span) {
            ranges.push(span);
        }
        if node == root {
            break;
        }
        let Some(parent) = node.parent() else {
            break;
        };
        node = parent;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use crate::parse;

    #[test]
    fn selection_ranges_expand_from_the_token_to_the_file() {
        let source = "function main() -> Int { 1 }";
        let parsed = parse(source).unwrap();
        let offset = source.find("main").unwrap();
        let ranges = parsed.selection_ranges(offset);

        assert_eq!(ranges.first(), Some(&(9..13)));
        assert_eq!(ranges.last(), Some(&(0..source.len())));
        assert!(
            ranges
                .windows(2)
                .all(|pair| pair[0].start >= pair[1].start && pair[0].end <= pair[1].end),
            "{ranges:?}"
        );
    }

    #[test]
    fn selection_ranges_handle_the_end_of_the_file() {
        let source = "function main() -> Int { 1 }";
        let parsed = parse(source).unwrap();
        let ranges = parsed.selection_ranges(source.len());

        assert_eq!(ranges.last(), Some(&(0..source.len())));
    }

    #[test]
    fn selection_ranges_expand_from_a_hole_to_the_literal() {
        let source = "function f(x: Int) -> String { \"a \\(x, width: 3) b\" }";
        let parsed = parse(source).unwrap();
        let offset = source.find("width").unwrap();
        let ranges = parsed.selection_ranges(offset);
        let texts: Vec<_> = ranges.iter().map(|range| &source[range.clone()]).collect();
        assert!(texts.contains(&"\\(x, width: 3)"), "{texts:?}");
        assert!(texts.contains(&"\"a \\(x, width: 3) b\""), "{texts:?}");
    }
}
