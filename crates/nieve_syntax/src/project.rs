use std::ops::Range;

use tree_sitter::Node;

use super::KeywordDocumentation;
use crate::{Diagnostic, documentation};

/// The manifest signatures, generated from the declarations in `nv/lang/project.nv`.
mod schema {
    pub(crate) struct Attribute {
        pub(crate) name: &'static str,
        pub(crate) parameters: &'static [Parameter],
    }

    pub(crate) struct Parameter {
        pub(crate) label: Option<&'static str>,
        pub(crate) kind: Kind,
        #[allow(dead_code)]
        pub(crate) default: bool,
    }

    #[derive(Clone, Copy)]
    pub(crate) enum Kind {
        /// A package name, the type with the `project_name` role.
        Name,
        /// A list of cases of the named enum.
        List(&'static str),
        /// One case of the named enum, or a call to a function that returns it.
        Case(&'static str),
    }

    include!(concat!(env!("OUT_DIR"), "/manifest_schema.rs"));
}

/// A permission requested by a package manifest.
pub use schema::ProjectPermission;
use schema::{ATTRIBUTES, Attribute, Kind, ProjectDependencySource};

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
    let attribute = ATTRIBUTES
        .iter()
        .find(|attribute| attribute.name == member)?;
    Some(KeywordDocumentation {
        topic: documentation::find(&format!("project::{}", attribute.name))?,
        span: path.byte_range(),
    })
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
            Self::Package { name, span, .. } => (schema::PACKAGE.name, name, span),
            Self::WorkspaceDependency { name, span } => (schema::DEPENDENCY.name, name, span),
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

/// A decoded manifest argument.
enum Value {
    Name(String, Range<usize>),
    Cases(Vec<&'static str>),
    Case(&'static str),
}

/// The case names of the declared manifest enum `name`.
fn cases(name: &str) -> Vec<&'static str> {
    match name {
        "Permission" => ProjectPermission::CASES
            .iter()
            .map(|(case, _)| *case)
            .collect(),
        "DependencySource" => ProjectDependencySource::CASES
            .iter()
            .map(|(case, _)| *case)
            .collect(),
        _ => Vec::new(),
    }
}

fn constructors(name: &str) -> Vec<(&'static str, &'static str)> {
    let found: Vec<(&'static str, &'static str)> = match name {
        "Permission" => ProjectPermission::CONSTRUCTORS
            .iter()
            .map(|(function, case)| (*function, case_name(ProjectPermission::CASES, *case)))
            .collect(),
        "DependencySource" => ProjectDependencySource::CONSTRUCTORS
            .iter()
            .map(|(function, case)| (*function, case_name(ProjectDependencySource::CASES, *case)))
            .collect(),
        _ => Vec::new(),
    };
    found
}

fn case_name<T: PartialEq>(cases: &[(&'static str, T)], value: T) -> &'static str {
    cases
        .iter()
        .find(|(_, case)| *case == value)
        .map_or("", |(name, _)| *name)
}

/// Decode one argument value against the declared parameter kind.
fn decode(kind: Kind, value: Node<'_>, source: &str) -> Option<Value> {
    match kind {
        Kind::Name => {
            if !matches!(value.kind(), "identifier" | "qualified_name") {
                return None;
            }
            Some(Value::Name(path_text(value, source)?, value.byte_range()))
        }
        Kind::List(element) => {
            if value.kind() != "collection" {
                return None;
            }
            let mut cursor = value.walk();
            value
                .named_children(&mut cursor)
                .filter(|child| !child.is_extra())
                .map(|case| shorthand(element, case, source))
                .collect::<Option<Vec<_>>>()
                .map(Value::Cases)
        }
        Kind::Case(name) => match value.kind() {
            "variant_shorthand" => shorthand(name, value, source).map(Value::Case),
            "call_expression" => {
                let callee = source.get(value.child_by_field_name("callee")?.byte_range())?;
                let arguments = value.child_by_field_name("arguments")?;
                let mut cursor = arguments.walk();
                if value.child_by_field_name("type_arguments").is_some()
                    || arguments
                        .named_children(&mut cursor)
                        .any(|child| child.kind() == "argument")
                {
                    return None;
                }
                constructors(name)
                    .into_iter()
                    .find(|(function, _)| *function == callee)
                    .map(|(_, case)| Value::Case(case))
            }
            _ => None,
        },
    }
}

fn shorthand(enumeration: &str, case: Node<'_>, source: &str) -> Option<&'static str> {
    if case.kind() != "variant_shorthand"
        || case.child_by_field_name("arguments").is_some()
        || case.child_by_field_name("type_arguments").is_some()
    {
        return None;
    }
    let name = source.get(case.child_by_field_name("name")?.byte_range())?;
    cases(enumeration).into_iter().find(|case| *case == name)
}

fn example(kind: Kind) -> String {
    match kind {
        Kind::Name => "a name".to_owned(),
        Kind::List(element) => format!(
            "[{}]",
            cases(element)
                .iter()
                .map(|case| format!(".{case}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Kind::Case(name) => constructors(name).first().map_or_else(
            || {
                cases(name)
                    .first()
                    .map_or_else(String::new, |case| format!(".{case}"))
            },
            |(function, _)| format!("{function}()"),
        ),
    }
}

/// Project graph discovery uses only the generic annotation tree, source text and the declared
/// manifest signatures.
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
    let fail =
        |span, message: String| Err(Diagnostic::error("nv::project::annotation", message, span));
    let Some(attribute) = ATTRIBUTES.iter().find(|attribute| attribute.name == name) else {
        let names = ATTRIBUTES
            .iter()
            .map(|attribute| format!("`{}`", attribute.name))
            .collect::<Vec<_>>()
            .join(" or ");
        return Some(fail(
            path.byte_range(),
            format!("expected {names} after `project::`"),
        ));
    };
    let values = match bind(attribute, node, path, source) {
        Ok(values) => values,
        Err((span, message)) => return Some(fail(span, message)),
    };
    let mut values = values.into_iter();
    let Some(Some(Value::Name(name, span))) = values.next() else {
        return Some(fail(
            path.byte_range(),
            "expected a package name".to_owned(),
        ));
    };
    if attribute.name == schema::DEPENDENCY.name {
        let workspace = case_name(
            ProjectDependencySource::CASES,
            ProjectDependencySource::Workspace,
        );
        return Some(match values.next() {
            Some(Some(Value::Case(case))) if case == workspace => {
                Ok(ProjectAnnotation::WorkspaceDependency { name, span })
            }
            _ => {
                let (label, kind) = attribute
                    .parameters
                    .get(1)
                    .map_or(("source", Kind::Name), |p| {
                        (p.label.unwrap_or_default(), p.kind)
                    });
                fail(
                    span,
                    format!(
                        "expected `{label}: {}` for the {}",
                        example(kind),
                        attribute.name
                    ),
                )
            }
        });
    }
    let permissions = values
        .next()
        .flatten()
        .map(|value| match value {
            Value::Cases(cases) => cases
                .into_iter()
                .filter_map(|case| {
                    ProjectPermission::CASES
                        .iter()
                        .find(|(name, _)| *name == case)
                        .map(|(_, permission)| *permission)
                })
                .collect(),
            _ => Vec::new(),
        })
        .unwrap_or_default();
    Some(Ok(ProjectAnnotation::Package {
        name,
        span,
        permissions,
    }))
}

/// Match the arguments of a manifest annotation to the declared parameters, positional ones in
/// order and labeled ones by label. Labels the declaration does not have are ignored.
fn bind(
    attribute: &Attribute,
    node: Node<'_>,
    path: Node<'_>,
    source: &str,
) -> Result<Vec<Option<Value>>, (Range<usize>, String)> {
    let mut values: Vec<Option<Value>> = attribute.parameters.iter().map(|_| None).collect();
    let Some(list) = node.child_by_field_name("arguments") else {
        return Err((path.byte_range(), "expected a package name".to_owned()));
    };
    let mut cursor = list.walk();
    let mut positional = attribute
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, parameter)| parameter.label.is_none())
        .map(|(index, _)| index);
    for argument in list
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "argument")
    {
        let label = argument
            .child_by_field_name("label")
            .and_then(|label| source.get(label.byte_range()));
        let slot = match label {
            None => positional.next(),
            Some(label) => attribute
                .parameters
                .iter()
                .position(|parameter| parameter.label == Some(label)),
        };
        let Some(slot) = slot else { continue };
        let parameter = &attribute.parameters[slot];
        if values[slot].is_some() {
            return Err((
                argument.byte_range(),
                format!(
                    "{} {} can be specified only once",
                    attribute.name,
                    parameter.label.unwrap_or_default()
                ),
            ));
        }
        let value = argument
            .child_by_field_name("value")
            .and_then(|value| decode(parameter.kind, value, source));
        match (value, parameter.kind, label) {
            (Some(value), ..) => values[slot] = Some(value),
            (None, Kind::List(element), Some(label)) => {
                return Err((
                    argument.byte_range(),
                    format!(
                        "expected a list of {} {label} such as `{}`",
                        attribute.name,
                        example(Kind::List(element))
                    ),
                ));
            }
            // A missing or malformed name or source is reported by the caller.
            (None, ..) => {
                if slot == 0 {
                    break;
                }
            }
        }
    }
    Ok(values)
}

/// The member of the manifest module that `path` names, under the bundled path spellings.
fn manifest_member(path: &str) -> Option<&str> {
    let namespace = schema::MODULE.strip_prefix("lang::")?;
    [
        format!("{namespace}::"),
        format!("nv::{namespace}::"),
        format!("{}::", schema::MODULE),
        format!("nv::{}::", schema::MODULE),
    ]
    .into_iter()
    .find_map(|prefix| path.strip_prefix(prefix.as_str()))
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
