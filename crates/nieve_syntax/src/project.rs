use tree_sitter::Node;

use super::{Completion, KeywordDocumentation, attribute};
use crate::documentation;

pub(super) fn documentation(token: Node<'_>, offset: usize) -> Option<KeywordDocumentation> {
    let node = token
        .parent()
        .filter(|node| node.kind() == "project_directive")?;
    let directive = node.child_by_field_name("directive")?;
    let topic = match directive.kind() {
        "package" => "project::package",
        "dependency" => "project::dependency",
        _ => return None,
    };
    let mut cursor = node.walk();
    let namespace = node
        .children(&mut cursor)
        .find(|child| child.kind() == "project")?;
    let span = namespace.start_byte()..directive.end_byte();
    if !span.contains(&offset) {
        return None;
    }
    Some(KeywordDocumentation {
        topic: documentation::find(topic)?,
        span,
    })
}

pub(super) fn complete(root: Node<'_>, source: &str, offset: usize) -> Vec<Completion<'static>> {
    let Some((_, range, prefix)) = attribute::name_edit(root, source, offset, "#![") else {
        return Vec::new();
    };
    [
        ("project::package", "project::package(name)", "$1"),
        (
            "project::dependency",
            "project::dependency(name, source: workspace())",
            "$1, source: workspace()",
        ),
    ]
    .into_iter()
    .filter(|(name, _, _)| name.starts_with(prefix))
    .map(|(name, signature, arguments)| {
        attribute::call_completion(name, signature, arguments, source, range.clone())
    })
    .collect()
}

pub(super) fn directives<'tree, 'a>(
    root: Node<'tree>,
    source: &'a str,
) -> impl Iterator<Item = (&'static str, String, std::ops::Range<usize>)> + use<'tree, 'a> {
    (0..root.named_child_count()).filter_map(move |index| {
        let node = root.named_child(index as u32)?;
        if node.kind() != "project_directive" || node.has_error() {
            return None;
        }
        let directive = node.child_by_field_name("directive")?.kind();
        if directive == "dependency" && node.child_by_field_name("source").is_none() {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let span = name.byte_range();
        let mut cursor = name.walk();
        let name = name
            .named_children(&mut cursor)
            .filter(|child| child.kind() == "identifier")
            .map(|part| &source[part.byte_range()])
            .collect::<Vec<_>>()
            .join("::");
        Some((directive, name, span))
    })
}

pub(super) fn missing_part(node: Node<'_>) -> Option<(usize, &'static str)> {
    const DIRECTIVE: &str = "expected `package` or `dependency` after `project::`";
    const ARGUMENTS: &str = "expected project attribute arguments in parentheses";
    const SOURCE: &str = "expected `source: workspace()` for the dependency";
    if node.kind() == "project_directive" {
        let close = node.child_by_field_name("close")?.start_byte();
        let Some(directive) = node.child_by_field_name("directive") else {
            let partial = node.named_child(0).filter(|child| child.is_error());
            return Some((partial.map_or(close, |child| child.start_byte()), DIRECTIVE));
        };
        let Some(arguments_close) = node.child_by_field_name("arguments_close") else {
            return Some((close, ARGUMENTS));
        };
        let offset = arguments_close.start_byte();
        if node.child_by_field_name("name").is_none() {
            return Some((offset, "expected a package name"));
        }
        if directive.kind() == "dependency" && node.child_by_field_name("source").is_none() {
            let name = node.child_by_field_name("name")?;
            let invalid_source = name.next_named_sibling().filter(|child| child.is_error());
            return Some((
                invalid_source.map_or(offset, |child| child.start_byte()),
                SOURCE,
            ));
        }
    } else if node.is_error() {
        let opener = node.child(0)?;
        if opener.kind() != "#![" {
            return None;
        }
        return match opener.next_sibling() {
            None => Some((
                opener.end_byte(),
                "expected an inner attribute name after `#![`",
            )),
            Some(child) if child.kind() == "]" => Some((
                child.start_byte(),
                "expected an inner attribute name after `#![`",
            )),
            Some(project) if project.kind() == "project" => match project.next_sibling() {
                Some(separator) if separator.kind() == "::" => match separator.next_sibling() {
                    Some(part) if matches!(part.kind(), "package" | "dependency") => {
                        let Some(open) = part.next_sibling().filter(|child| child.kind() == "(")
                        else {
                            return Some((part.end_byte(), ARGUMENTS));
                        };
                        match node.child(node.child_count() as u32 - 1)?.kind() {
                            ")" => Some((
                                node.end_byte(),
                                "expected `]` to close the project attribute",
                            )),
                            "(" => Some((open.end_byte(), "expected a package name")),
                            _ => Some((
                                node.end_byte(),
                                "expected `)` to close the project attribute arguments",
                            )),
                        }
                    }
                    _ => Some((separator.end_byte(), DIRECTIVE)),
                },
                _ => Some((
                    project.end_byte(),
                    "expected `::package` or `::dependency` after `project`",
                )),
            },
            _ => None,
        };
    }
    None
}
