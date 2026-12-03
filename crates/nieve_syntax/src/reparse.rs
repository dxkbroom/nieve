//! Check whether error recovery stayed within a complete top-level function.

use std::ops::Range;

use tree_sitter::Node;

use super::{ParsedSource, parse};

/// An intact function body is delimited by concrete braces. Only reuse a recovered file tree
/// when the edit leaves that function's boundaries intact, all siblings still have their
/// previous syntax, and a fresh parse of the function agrees with its recovered subtree.
pub(super) fn verified_function_recovery(
    previous: &ParsedSource,
    parsed: &ParsedSource,
    old: Range<usize>,
    new_end: usize,
    text: &str,
) -> bool {
    let Some(before) = enclosing_function(previous.root(), old.clone()) else {
        return false;
    };
    let Some(after) = enclosing_function(parsed.root(), old.start..new_end) else {
        return false;
    };
    let delta = new_end as isize - old.end as isize;
    if before.start_byte() != after.start_byte()
        || before.end_byte().checked_add_signed(delta) != Some(after.end_byte())
        || !after.has_error()
        || !intact_body(before, &old)
        || !intact_body(after, &(old.start..new_end))
        || !unchanged_siblings(previous.root(), parsed.root(), before, after, delta)
    {
        return false;
    }
    let Some(fragment) = text.get(after.byte_range()) else {
        return false;
    };
    let Ok(fresh) = parse(fragment) else {
        return false;
    };
    let root = fresh.root();
    root.named_child_count() == 1
        && root
            .named_child(0)
            .is_some_and(|only| same_syntax_shape(only, after))
}

/// The old and new item must occupy the same region once the edit delta is applied. The
/// caller also checks the parser's changed ranges before treating this as an item-only edit.
pub(super) fn contained_function<'tree>(
    previous: &ParsedSource,
    parsed: &'tree ParsedSource,
    old: &Range<usize>,
    new_end: usize,
) -> Option<Node<'tree>> {
    let before = enclosing_function(previous.root(), old.clone())?;
    let after = enclosing_function(parsed.root(), old.start..new_end)?;
    let delta = new_end as isize - old.end as isize;
    (before.start_byte() == after.start_byte()
        && before.end_byte().checked_add_signed(delta) == Some(after.end_byte())
        && previous.root().child_count() == parsed.root().child_count()
        && intact_body(before, old)
        && intact_body(after, &(old.start..new_end)))
    .then_some(after)
}

fn enclosing_function(root: Node<'_>, range: Range<usize>) -> Option<Node<'_>> {
    let mut node = root.named_descendant_for_byte_range(range.start, range.end)?;
    while let Some(parent) = node.parent() {
        if parent == root {
            return (node.kind() == "function_declaration").then_some(node);
        }
        node = parent;
    }
    None
}

fn intact_body(function: Node<'_>, edit: &Range<usize>) -> bool {
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    let open = body.child(0);
    let close = body.child(body.child_count().saturating_sub(1) as u32);
    matches!((open, close), (Some(open), Some(close))
        if open.kind() == "{" && close.kind() == "}"
            && !open.is_missing() && !close.is_missing()
            && open.end_byte() <= edit.start && edit.end <= close.start_byte())
}

fn unchanged_siblings(
    old: Node<'_>,
    new: Node<'_>,
    before: Node<'_>,
    after: Node<'_>,
    delta: isize,
) -> bool {
    old.child_count() == new.child_count()
        && old
            .children(&mut old.walk())
            .zip(new.children(&mut new.walk()))
            .all(|(a, b)| {
                if a == before {
                    return b == after;
                }
                let offset = if a.start_byte() >= before.end_byte() {
                    delta
                } else {
                    0
                };
                b != after
                    && !a.has_error()
                    && !b.has_error()
                    && a.start_byte().checked_add_signed(offset) == Some(b.start_byte())
                    && a.end_byte().checked_add_signed(offset) == Some(b.end_byte())
                    && (a.id() == b.id() || same_syntax_shape(a, b))
            })
}

/// Compare ordered children, field assignments and relative ranges of two syntax subtrees.
pub fn same_syntax_shape(old: Node<'_>, new: Node<'_>) -> bool {
    let old_start = old.start_byte();
    let new_start = new.start_byte();
    let mut old = old.walk();
    let mut new = new.walk();
    loop {
        let a = old.node();
        let b = new.node();
        if a.kind_id() != b.kind_id()
            || old.field_id() != new.field_id()
            || a.is_missing() != b.is_missing()
            || a.start_byte() - old_start != b.start_byte() - new_start
            || a.end_byte() - old_start != b.end_byte() - new_start
        {
            return false;
        }
        let descended = old.goto_first_child();
        if descended != new.goto_first_child() {
            return false;
        }
        if descended {
            continue;
        }
        loop {
            let sibling = old.goto_next_sibling();
            if sibling != new.goto_next_sibling() {
                return false;
            }
            if sibling {
                break;
            }
            if !old.goto_parent() {
                return true;
            }
            new.goto_parent();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::verified_function_recovery;
    use crate::{parse, parse_with};
    use indoc::indoc;
    use tree_sitter::{InputEdit, Point};

    #[test]
    fn validates_recovery_in_one_function() {
        let source = indoc! {"
            function first() -> Int {
                1
            }

            function second() -> Int { 2 }
        "};
        let previous = parse(source).unwrap();
        let start = source.find('1').unwrap();
        let mut text = source.to_owned();
        text.replace_range(start..start + 1, "(");
        let mut tree = previous.tree.clone();
        tree.edit(&InputEdit {
            start_byte: start,
            old_end_byte: start + 1,
            new_end_byte: start + 1,
            start_position: Point::new(1, 4),
            old_end_position: Point::new(1, 5),
            new_end_position: Point::new(1, 5),
        });
        let incremental = parse_with(&text, Some(&tree)).unwrap();
        assert!(verified_function_recovery(
            &previous,
            &incremental,
            start..start + 1,
            start + 1,
            &text,
        ));
        let fresh = parse(&text).unwrap();
        assert_eq!(incremental.pretty_tree(&text), fresh.pretty_tree(&text));
        assert_eq!(incremental.syntax_diagnostics(), fresh.syntax_diagnostics());
    }

    #[test]
    fn rejects_recovery_that_can_move_a_function_boundary() {
        let text = "function first() -> Int { 1 }
function second() -> Int { 2 }
";
        let before = parse(text).unwrap();
        let start = text.find('}').unwrap();
        let mut new_text = text.to_owned();
        new_text.remove(start);
        let after = parse(&new_text).unwrap();
        assert!(!verified_function_recovery(
            &before,
            &after,
            start..start + 1,
            start,
            &new_text,
        ));
    }

    #[test]
    fn reparses_a_method_body_like_a_fresh_parse() {
        let source = indoc! {"
            impl User {
                function display_name(self) -> String {
                    self.name
                }
            }
        "};
        let previous = parse(source).unwrap();
        let start = source.find("self.name").unwrap();
        let replacement = "self.title";
        let mut text = source.to_owned();
        text.replace_range(start..start + "self.name".len(), replacement);
        let parsed = previous
            .reparse(source, start..start + "self.name".len(), replacement, &text)
            .unwrap();
        let fresh = parse(&text).unwrap();
        assert_eq!(parsed.pretty_tree(&text), fresh.pretty_tree(&text));
        let ast = parsed.ast(&text);
        match ast.inherent_impls[0].functions[0]
            .body
            .as_ref()
            .unwrap()
            .tail
            .as_ref()
            .unwrap()
        {
            crate::ast::Expr::Field { name, .. } => assert_eq!(name.text.as_str(), "title"),
            other => panic!("{other:?}"),
        }
    }
}
