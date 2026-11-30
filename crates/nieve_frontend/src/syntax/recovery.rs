use tree_sitter::Node;

use crate::Diagnostic;

pub(super) fn collect_diagnostics(node: Node<'_>, diagnostics: &mut Vec<Diagnostic>) {
    if node.is_missing() {
        diagnostics.push(Diagnostic {
            code: "nv::syntax::missing_token",
            message: format!("expected `{}`", node.kind()),
            span: node.byte_range(),
        });
    } else if node.is_error() {
        diagnostics.push(Diagnostic {
            code: "nv::syntax::unexpected_input",
            message: "unexpected input".to_owned(),
            span: node.byte_range(),
        });
    } else if node.has_error() {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            collect_diagnostics(child, diagnostics);
        }
    }
}
