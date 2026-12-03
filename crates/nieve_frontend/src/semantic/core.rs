use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::{
    ParsedSource,
    ast::{Annotation, SourceFile},
    parse,
};

pub(crate) const SOURCES: &[(&str, &str)] = &[
    ("op", include_str!("../../nv/src/op.nv")),
    ("numeric", include_str!("../../nv/src/numeric.nv")),
    ("types", include_str!("../../nv/src/types.nv")),
    ("control", include_str!("../../nv/src/control.nv")),
    ("prelude", include_str!("../../nv/src/prelude.nv")),
];

pub(super) fn parsed() -> &'static [ParsedSource] {
    static PARSED: OnceLock<Vec<ParsedSource>> = OnceLock::new();
    PARSED.get_or_init(|| {
        SOURCES
            .iter()
            .map(|(module, text)| {
                let parsed = parse(text).unwrap_or_else(|error| panic!("nv::{module}: {error}"));
                assert!(
                    parsed.syntax_diagnostics().is_empty(),
                    "invalid syntax in nv::{module}: {:?}",
                    parsed.syntax_diagnostics()
                );
                parsed
            })
            .collect()
    })
}

pub(super) fn asts() -> &'static [SourceFile<'static>] {
    static ASTS: OnceLock<Vec<SourceFile<'static>>> = OnceLock::new();
    ASTS.get_or_init(|| {
        parsed()
            .iter()
            .zip(SOURCES)
            .map(|(parsed, (_, text))| parsed.ast(text))
            .collect()
    })
}

pub(super) fn annotation<'a>(annotations: &[Annotation<'a>], name: &str) -> Option<&'a str> {
    annotations
        .iter()
        .find(|item| item.name.text == name)
        .map(|item| {
            item.content
                .text
                .strip_prefix('"')
                .and_then(|text| text.strip_suffix('"'))
                .unwrap_or(item.content.text)
        })
}

pub(crate) const DOC_ATTRIBUTE: &str = "meta::doc";
pub(crate) const QUALIFIED_DOC_ATTRIBUTE: &str = "nv::meta::doc";
pub(crate) const TYPE_ATTRIBUTES: &[&str] = &["compiler::primitive", "compiler::display"];
pub(crate) const INTRINSIC_ATTRIBUTES: &[&str] = &["compiler::intrinsic"];

pub(crate) fn is_doc_attribute(name: &str) -> bool {
    matches!(name, DOC_ATTRIBUTE | QUALIFIED_DOC_ATTRIBUTE)
}

pub(super) fn check_annotations(
    annotations: &[Annotation<'_>],
    allowed_compiler_attributes: &[&str],
    model: &mut super::model::SemanticModel<'_>,
) {
    let mut doc_seen = false;
    for annotation in annotations {
        let invalid = if is_doc_attribute(annotation.name.text) {
            if std::mem::replace(&mut doc_seen, true) {
                Some("a declaration has at most one documentation attribute")
            } else if !annotation.markdown {
                Some("expected a Markdown literal such as `#:md(\"Description\")` for `meta::doc`")
            } else {
                None
            }
        } else if !allowed_compiler_attributes.contains(&annotation.name.text) {
            Some("attribute is not supported on this declaration")
        } else if annotation.markdown {
            Some("a compiler hook name must be a string")
        } else {
            None
        };
        if let Some(message) = invalid {
            model.diagnostics.push(crate::Diagnostic {
                code: "nv::semantic::annotation",
                message: message.into(),
                span: annotation.name.span.clone(),
            });
        } else if let Some(span) = super::literals::string_escape_error(annotation.content.text) {
            model.diagnostics.push(crate::Diagnostic {
                code: "nv::syntax::string_escape",
                message: "invalid string escape".into(),
                span: annotation.content.span.start + span.start
                    ..annotation.content.span.start + span.end,
            });
        }
    }
}

pub(super) fn documentation(annotations: &[Annotation<'_>]) -> Option<String> {
    let annotation = annotations
        .iter()
        .find(|item| is_doc_attribute(item.name.text) && item.markdown)?;
    let text = annotation.content.text;
    super::literals::string_escape_error(text)
        .is_none()
        .then_some(())?;
    let mut chars = text.strip_prefix('"')?.strip_suffix('"')?.chars();
    let mut decoded = String::new();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            decoded.push(ch);
            continue;
        }
        decoded.push(match chars.next()? {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            'u' => {
                chars.next()?;
                let digits: String = chars.by_ref().take_while(|&ch| ch != '}').collect();
                char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?
            }
            escaped => escaped,
        });
    }
    Some(decoded)
}

pub(super) fn literal_type(fractional: bool) -> &'static str {
    let (integer, fraction) = asts()
        .iter()
        .find_map(|ast| ast.literal_defaults.as_ref())
        .expect("nv prelude declares literal defaults");
    if fractional {
        fraction.text
    } else {
        integer.text
    }
}

const PATHS: &[&str] = &[
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/op.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/numeric.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/types.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/control.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/prelude.nv"),
];
static MATERIALIZED: OnceLock<Option<Vec<PathBuf>>> = OnceLock::new();

pub(crate) fn module_at_path(path: &Path) -> Option<usize> {
    PATHS
        .iter()
        .position(|file| path == Path::new(file))
        .or_else(|| {
            MATERIALIZED
                .get()?
                .as_ref()?
                .iter()
                .position(|file| path == file)
        })
}

pub(crate) fn source_at(index: usize) -> Option<(&'static Path, &'static str)> {
    let (_, source) = SOURCES.get(index)?;
    let build_path = Path::new(PATHS[index]);
    if fs::read_to_string(build_path).is_ok_and(|text| text == *source) {
        return Some((build_path, source));
    }
    let paths = MATERIALIZED.get_or_init(|| materialize().ok()).as_ref()?;
    Some((paths.get(index)?.as_path(), source))
}

fn materialize() -> std::io::Result<Vec<PathBuf>> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("nieve-core-{}-{timestamp}", std::process::id()));
    fs::create_dir(&root)?;
    fs::write(root.join("package.nv"), include_str!("../../nv/package.nv"))?;
    let source_root = root.join("src");
    fs::create_dir(&source_root)?;
    SOURCES
        .iter()
        .map(|(module, source)| {
            let path = source_root.join(format!("{module}.nv"));
            fs::write(&path, source)?;
            Ok(path)
        })
        .collect()
}

pub(super) fn valid_hook(hook: Option<&str>, function: &super::model::FunctionInfo<'_>) -> bool {
    let types: Vec<_> = function
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.label,
                parameter.ty.as_ref().map(ToString::to_string),
            )
        })
        .collect();
    let result = function.return_type.as_ref().map(ToString::to_string);
    let required: (&[(_, &str)], &str) = match hook {
        Some("int64.add" | "int64.subtract" | "int64.divide" | "int64.multiply") => {
            (&[(None, "Int"), (None, "Int")], "Int")
        }
        Some("int64.less_than" | "int64.equals") => (&[(None, "Int"), (None, "Int")], "Bool"),
        Some("bool.equals") => (&[(None, "Bool"), (None, "Bool")], "Bool"),
        Some("string.equals") => (&[(None, "String"), (None, "String")], "Bool"),
        Some("string.concat") => (&[(None, "String"), (None, "String")], "String"),
        Some("list.concat") => (&[(None, "List<T>"), (None, "List<T>")], "List<T>"),
        Some("list.get") => (&[(None, "List<T>"), (Some("at"), "Int")], "Option<T>"),
        Some("control.throw") => {
            return types.as_slice() == [(None, Some("E".into()))]
                && result.as_deref() == Some("Never")
                && function
                    .error_type
                    .as_ref()
                    .is_some_and(|ty| ty.to_string() == "E");
        }
        _ => return false,
    };
    types.len() == required.0.len()
        && types
            .iter()
            .zip(required.0)
            .all(|((label, ty), (expected_label, expected))| {
                label == expected_label && ty.as_deref() == Some(*expected)
            })
        && result.as_deref() == Some(required.1)
        && function.error_type.is_none()
}
