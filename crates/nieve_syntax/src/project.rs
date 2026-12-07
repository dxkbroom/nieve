use std::ops::Range;

use tree_sitter::Node;

use super::KeywordDocumentation;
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
    let path_name = path_text(path, source)?;
    let member = manifest_member(&path_name)?;
    if !matches!(member, "package" | "dependency") {
        return None;
    }
    Some(KeywordDocumentation {
        topic: documentation::find(&format!("project::{member}"))?,
        span: path.byte_range(),
    })
}

/// A permission requested by a package manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectPermission {
    LangItems,
    Intrinsics,
}

/// Information needed before module and type resolution can begin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectAnnotation {
    Package {
        name: String,
        span: Range<usize>,
        permissions: Vec<ProjectPermission>,
    },
    WorkspaceDependency {
        name: String,
        span: Range<usize>,
    },
}

impl ProjectAnnotation {
    pub(super) fn into_parts(self) -> (&'static str, String, Range<usize>) {
        match self {
            Self::Package { name, span, .. } => ("package", name, span),
            Self::WorkspaceDependency { name, span } => ("dependency", name, span),
        }
    }
}

pub(super) fn directives<'tree, 'a>(
    root: Node<'tree>,
    source: &'a str,
) -> impl Iterator<Item = ProjectAnnotation> + use<'tree, 'a> {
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
) -> impl Iterator<Item = Result<ProjectAnnotation, Diagnostic>> + use<'tree, 'a> {
    (0..root.named_child_count())
        .map_while(move |index| root.named_child(index as u32))
        .filter(|node| !node.is_extra())
        .take_while(|node| node.kind() == "inner_annotation" || node.is_error())
        .filter_map(move |node| directive(node, source))
}

/// Project graph discovery uses only the generic annotation tree and source text.
pub(crate) fn directive(
    node: Node<'_>,
    source: &str,
) -> Option<Result<ProjectAnnotation, Diagnostic>> {
    if node.kind() != "inner_annotation"
        || node.has_error()
        || node.child_by_field_name("close").is_none()
    {
        return None;
    }
    let path = node.child_by_field_name("name")?;
    let name = path_text(path, source)?;
    let name = manifest_member(&name)?;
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
    let name = path_text(value, source)?;
    let span = value.byte_range();
    if directive == "dependency" {
        if !args
            .next()
            .is_some_and(|arg| workspace_argument(arg, source))
        {
            return Some(fail(
                span,
                "expected `source: workspace()` for the dependency",
            ));
        }
        return Some(Ok(ProjectAnnotation::WorkspaceDependency { name, span }));
    }
    let mut permissions = None;
    for arg in args {
        if arg
            .child_by_field_name("label")
            .and_then(|label| source.get(label.byte_range()))
            != Some("permissions")
        {
            continue;
        }
        if permissions.is_some() {
            return Some(fail(
                arg.byte_range(),
                "package permissions can be specified only once",
            ));
        }
        let Some(requested) = arg
            .child_by_field_name("value")
            .and_then(|node| permission_list(node, source))
        else {
            return Some(fail(
                arg.byte_range(),
                "expected a list of package permissions such as `[.LangItems, .Intrinsics]`",
            ));
        };
        permissions = Some(requested);
    }
    Some(Ok(ProjectAnnotation::Package {
        name,
        span,
        permissions: permissions.unwrap_or_default(),
    }))
}

fn permission_list(node: Node<'_>, source: &str) -> Option<Vec<ProjectPermission>> {
    if node.kind() != "collection" {
        return None;
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|child| !child.is_extra())
        .map(|case| {
            if case.kind() != "variant_shorthand"
                || case.child_by_field_name("arguments").is_some()
                || case.child_by_field_name("type_arguments").is_some()
            {
                return None;
            }
            match source.get(case.child_by_field_name("name")?.byte_range())? {
                "LangItems" => Some(ProjectPermission::LangItems),
                "Intrinsics" => Some(ProjectPermission::Intrinsics),
                _ => None,
            }
        })
        .collect()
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
    if value.child_by_field_name("type_arguments").is_some() {
        return false;
    }
    match value.kind() {
        "variant_shorthand" => {
            value.child_by_field_name("arguments").is_none()
                && value
                    .child_by_field_name("name")
                    .and_then(|name| source.get(name.byte_range()))
                    == Some("Workspace")
        }
        "call_expression" => {
            value
                .child_by_field_name("callee")
                .and_then(|callee| source.get(callee.byte_range()))
                == Some("workspace")
                && value.child_by_field_name("arguments").is_some_and(|args| {
                    let mut cursor = args.walk();
                    !args
                        .named_children(&mut cursor)
                        .any(|child| child.kind() == "argument")
                })
        }
        _ => false,
    }
}

fn manifest_member(path: &str) -> Option<&str> {
    [
        "project::",
        "nv::project::",
        "lang::project::",
        "nv::lang::project::",
    ]
    .into_iter()
    .find_map(|namespace| path.strip_prefix(namespace))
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
