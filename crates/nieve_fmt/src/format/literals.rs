//! String, char and byte literals. Contents are never rewritten; holes are formatted.

use tree_sitter::Node;

use super::FormatContext;
use crate::document::Doc;

pub(super) fn format_literal<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    match node.kind() {
        "string" | "byte_string" => format_string_like(ctx, node),
        "raw_string" | "char" | "byte" => Doc::text(ctx.text(node)),
        _ => ctx.format_children_default(node),
    }
}

fn format_string_like<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    // Copy the literal's outer source so quotes and escapes stay byte-identical, but replace each
    // interpolation span with a formatted hole so expressions inside `\(..)` still get layout.
    let mut parts = Vec::new();
    let mut cursor = node.start_byte();
    let mut walk = node.walk();
    let interpolations: Vec<_> = node
        .children(&mut walk)
        .filter(|child| child.kind() == "interpolation")
        .collect();
    for hole in interpolations {
        if hole.start_byte() > cursor {
            parts.push(Doc::text(ctx.source[cursor..hole.start_byte()].to_owned()));
        }
        parts.push(format_interpolation(ctx, hole));
        cursor = hole.end_byte();
    }
    if cursor < node.end_byte() {
        parts.push(Doc::text(ctx.source[cursor..node.end_byte()].to_owned()));
    }
    Doc::concat(parts)
}

pub(super) fn format_interpolation<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    let open = node
        .child_by_field_name("open")
        .map(|child| ctx.text(child))
        .unwrap_or("\\(");
    let close = node
        .child_by_field_name("close")
        .map(|child| ctx.text(child))
        .unwrap_or(")");
    let args: Vec<_> = {
        let mut walk = node.walk();
        node.children(&mut walk)
            .filter(|child| child.kind() == "argument")
            .collect()
    };
    if args.is_empty() {
        return Doc::concat([Doc::text(open), Doc::text(close)]);
    }
    let mut inner = Vec::new();
    for (index, arg) in args.into_iter().enumerate() {
        if index > 0 {
            inner.push(Doc::text(","));
            inner.push(Doc::Line);
        }
        inner.push(ctx.format_node(arg));
    }
    Doc::group(Doc::concat([
        Doc::text(open),
        Doc::indent(Doc::concat([Doc::SoftLine, Doc::concat(inner)])),
        Doc::SoftLine,
        Doc::text(close),
    ]))
}
