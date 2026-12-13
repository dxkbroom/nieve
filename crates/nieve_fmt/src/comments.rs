//! Attach CST comments to the nearest owning node (leading, trailing, or dangling).

use std::collections::HashMap;

use tree_sitter::Node;

/// A `//` comment and where it should print relative to a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comment<'tree> {
    pub node: Node<'tree>,
}

impl<'tree> Comment<'tree> {
    pub fn text(self, source: &str) -> &str {
        &source[self.node.byte_range()]
    }
}

/// Comments keyed by the owning node's start byte.
#[derive(Debug, Default)]
pub struct CommentMap<'tree> {
    leading: HashMap<usize, Vec<Comment<'tree>>>,
    trailing: HashMap<usize, Vec<Comment<'tree>>>,
    dangling: HashMap<usize, Vec<Comment<'tree>>>,
}

impl<'tree> CommentMap<'tree> {
    #[cfg(test)]
    pub fn leading(&self, node: Node<'tree>) -> &[Comment<'tree>] {
        self.leading
            .get(&node.start_byte())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    #[cfg(test)]
    pub fn trailing(&self, node: Node<'tree>) -> &[Comment<'tree>] {
        self.trailing
            .get(&node.start_byte())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    #[cfg(test)]
    pub fn dangling(&self, node: Node<'tree>) -> &[Comment<'tree>] {
        self.dangling
            .get(&node.start_byte())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn take_leading(&mut self, node: Node<'tree>) -> Vec<Comment<'tree>> {
        self.leading.remove(&node.start_byte()).unwrap_or_default()
    }

    pub fn take_trailing(&mut self, node: Node<'tree>) -> Vec<Comment<'tree>> {
        self.trailing.remove(&node.start_byte()).unwrap_or_default()
    }

    pub fn take_dangling(&mut self, node: Node<'tree>) -> Vec<Comment<'tree>> {
        self.dangling.remove(&node.start_byte()).unwrap_or_default()
    }
}

/// Build a comment map for `root` using Biome-style placement rules.
pub fn attach<'tree>(root: Node<'tree>, source: &str) -> CommentMap<'tree> {
    let mut comments = Vec::new();
    collect_comments(root, &mut comments);
    let mut owners = Vec::new();
    collect_owners(root, &mut owners);

    let mut map = CommentMap::default();
    for comment in comments {
        place_comment(comment, source, &owners, root, &mut map);
    }
    map
}

fn collect_comments<'tree>(node: Node<'tree>, out: &mut Vec<Comment<'tree>>) {
    if node.kind() == "comment" {
        out.push(Comment { node });
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comments(child, out);
    }
}

fn collect_owners<'tree>(node: Node<'tree>, out: &mut Vec<Node<'tree>>) {
    if node.kind() == "comment" {
        return;
    }
    if node.is_named() || is_significant_token(node) {
        out.push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_owners(child, out);
    }
}

fn is_significant_token(node: Node<'_>) -> bool {
    !node.is_named() && !node.is_extra() && !node.kind().chars().all(char::is_whitespace)
}

fn place_comment<'tree>(
    comment: Comment<'tree>,
    source: &str,
    owners: &[Node<'tree>],
    root: Node<'tree>,
    map: &mut CommentMap<'tree>,
) {
    let start = comment.node.start_byte();
    let end = comment.node.end_byte();
    let previous = owners
        .iter()
        .copied()
        .filter(|node| node.end_byte() <= start)
        .max_by_key(|node| node.end_byte());
    let next = owners
        .iter()
        .copied()
        .filter(|node| node.start_byte() >= end)
        .min_by_key(|node| node.start_byte());

    if let Some(previous) = previous
        && same_line(source, previous.end_byte(), start)
        && !is_container(previous)
    {
        map.trailing
            .entry(previous.start_byte())
            .or_default()
            .push(comment);
        return;
    }

    if let Some(next) = next {
        map.leading
            .entry(next.start_byte())
            .or_default()
            .push(comment);
        return;
    }

    if let Some(previous) = previous
        && is_container(previous)
    {
        map.dangling
            .entry(previous.start_byte())
            .or_default()
            .push(comment);
        return;
    }

    map.dangling
        .entry(root.start_byte())
        .or_default()
        .push(comment);
}

fn same_line(source: &str, left: usize, right: usize) -> bool {
    !source[left..right].contains('\n')
}

fn is_container(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "source_file"
            | "block"
            | "parameter_list"
            | "argument_list"
            | "collection"
            | "match_expression"
            | "struct_declaration"
            | "enum_declaration"
            | "trait_declaration"
            | "impl_declaration"
            | "inherent_impl"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nieve_syntax::parse;

    #[test]
    fn attaches_leading_and_trailing_comments() {
        let source = "// lead\nfunction main() -> Int { // trail\n    1\n}\n";
        let parsed = parse(source).unwrap();
        assert!(!parsed.root().has_error(), "{}", parsed.pretty_tree(source));
        let map = attach(parsed.root(), source);
        let mut cursor = parsed.root().walk();
        let function = parsed
            .root()
            .named_children(&mut cursor)
            .find(|node| node.kind() == "function_declaration")
            .expect("function_declaration");
        let leading = map.leading(function);
        assert_eq!(leading.len(), 1);
        assert_eq!(leading[0].text(source), "// lead");
        let block = function.child_by_field_name("body").unwrap();
        let open = block.child(0).unwrap();
        let trailing = map.trailing(open);
        let dangling = map.dangling(block);
        assert!(
            trailing.len() == 1 || dangling.len() == 1,
            "open={} trailing={} dangling={}",
            open.kind(),
            trailing.len(),
            dangling.len()
        );
    }
}
