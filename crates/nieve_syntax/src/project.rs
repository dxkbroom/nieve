use std::ops::Range;

use tree_sitter::Node;

use super::{Completion, KeywordDocumentation, attribute};
use crate::{Diagnostic, documentation};

pub(super) fn documentation(
    root: Node<'_>,
    source: &str,
    offset: usize,
) -> Option<KeywordDocumentation> {
    let token = root.descendant_for_byte_range(offset, offset.checked_add(1)?)?;
    let path = if token.kind() == "module_path" {
        token
    } else {
        token.parent()?
    };
    let annotation = path
        .parent()
        .filter(|node| node.kind() == "inner_annotation")?;
    if annotation.child_by_field_name("name")? != path {
        return None;
    }
    let name = path_text(path, source)?;
    if !matches!(name.as_str(), "project::package" | "project::dependency") {
        return None;
    }
    Some(KeywordDocumentation {
        topic: documentation::find(&name)?,
        span: path.byte_range(),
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

type Directive = (&'static str, String, Range<usize>);

pub(super) fn directives<'tree, 'a>(
    root: Node<'tree>,
    source: &'a str,
) -> impl Iterator<Item = Directive> + use<'tree, 'a> {
    read_directives(root, source).filter_map(Result::ok)
}

pub(super) fn diagnostics(root: Node<'_>, source: &str) -> Vec<Diagnostic> {
    read_directives(root, source)
        .filter_map(Result::err)
        .collect()
}

fn read_directives<'tree, 'a>(
    root: Node<'tree>,
    source: &'a str,
) -> impl Iterator<Item = Result<Directive, Diagnostic>> + use<'tree, 'a> {
    (0..root.named_child_count())
        .map_while(move |index| root.named_child(index as u32))
        .filter(|node| !node.is_extra())
        .take_while(|node| node.kind() == "inner_annotation" || node.is_error())
        .filter_map(move |node| directive(node, source))
}

/// Project graph discovery uses only the generic annotation tree and source text.
pub(crate) fn directive(node: Node<'_>, source: &str) -> Option<Result<Directive, Diagnostic>> {
    if node.kind() != "inner_annotation"
        || node.has_error()
        || node.child_by_field_name("close").is_none()
    {
        return None;
    }
    let path = node.child_by_field_name("name")?;
    let name = path_text(path, source)?;
    let name = name.strip_prefix("project::")?;
    let fail = |span, message: &'static str| {
        Err(Diagnostic {
            code: "nv::project::annotation",
            message: message.into(),
            span,
        })
    };
    let directive = match name {
        "package" => "package",
        "dependency" => "dependency",
        _ => {
            return Some(fail(
                path.byte_range(),
                "expected `package` or `dependency` after `project::`",
            ));
        }
    };
    let Some(list) = node.child_by_field_name("arguments") else {
        return Some(fail(path.byte_range(), "expected a package name"));
    };
    let mut cursor = list.walk();
    let mut args = list
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument");
    let Some(value) = args
        .next()
        .filter(|arg| arg.child_by_field_name("label").is_none())
        .and_then(|arg| arg.child_by_field_name("value"))
        .filter(|value| matches!(value.kind(), "identifier" | "qualified_name"))
    else {
        return Some(fail(path.byte_range(), "expected a package name"));
    };
    if directive == "dependency"
        && !args
            .next()
            .is_some_and(|arg| workspace_argument(arg, source))
    {
        return Some(fail(
            value.byte_range(),
            "expected `source: workspace()` for the dependency",
        ));
    }
    Some(Ok((
        directive,
        path_text(value, source)?,
        value.byte_range(),
    )))
}

fn workspace_argument(argument: Node<'_>, source: &str) -> bool {
    let Some(label) = argument.child_by_field_name("label") else {
        return false;
    };
    if source.get(label.byte_range()) != Some("source") {
        return false;
    }
    let Some(value) = argument.child_by_field_name("value") else {
        return false;
    };
    value.kind() == "call_expression"
        && value
            .child_by_field_name("callee")
            .and_then(|callee| source.get(callee.byte_range()))
            == Some("workspace")
        && value.child_by_field_name("type_arguments").is_none()
        && value.child_by_field_name("arguments").is_some_and(|args| {
            let mut cursor = args.walk();
            !args
                .named_children(&mut cursor)
                .any(|child| child.kind() == "argument")
        })
}

fn path_text(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "identifier" {
        return Some(source.get(node.byte_range())?.to_owned());
    }
    let mut cursor = node.walk();
    let parts: Option<Vec<_>> = node
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "identifier")
        .map(|child| source.get(child.byte_range()))
        .collect();
    Some(parts?.join("::"))
}
