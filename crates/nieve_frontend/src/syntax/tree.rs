use std::fmt::Write;

use tree_sitter::Node;

pub(super) fn pretty(root: Node<'_>, source: &str) -> String {
    let mut output = String::new();
    let mut pending = vec![(root, None, 0)];
    while let Some((node, field, depth)) = pending.pop() {
        let _ = write!(output, "{:width$}", "", width = depth * 2);
        if let Some(field) = field {
            let _ = write!(output, "{field}: ");
        }
        if node.is_missing() {
            let _ = write!(output, "MISSING {:?}", node.kind());
        } else {
            output.push_str(node.kind());
            if node.child_count() == 0
                && node != root
                && let Some(text) = source.get(node.byte_range())
            {
                let _ = write!(output, " {text:?}");
            }
        }
        let start = node.start_position();
        let end = node.end_position();
        let _ = writeln!(
            output,
            " [{}:{}–{}:{}]",
            start.row + 1,
            start.column + 1,
            end.row + 1,
            end.column + 1
        );

        let mut cursor = node.walk();
        let start = pending.len();
        for (index, child) in node.children(&mut cursor).enumerate() {
            if child.is_named() || child.is_missing() || child.is_error() {
                pending.push((child, node.field_name_for_child(index as u32), depth + 1));
            }
        }
        pending[start..].reverse();
    }
    output
}
