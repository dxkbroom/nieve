use nieve_base::Name;
use std::path::Path;

use crate::{
    ParsedSource,
    ast::{Annotation, SourceFile},
    parse,
};

pub(crate) const SOURCES: &[(&str, &str)] = &[
    ("op", include_str!("../../nv/src/op.nv")),
    ("num", include_str!("../../nv/src/num.nv")),
    ("core", include_str!("../../nv/src/core.nv")),
    ("text", include_str!("../../nv/src/text.nv")),
    ("collections", include_str!("../../nv/src/collections.nv")),
    ("outcome", include_str!("../../nv/src/outcome.nv")),
    ("fs", include_str!("../../nv/src/fs.nv")),
    ("control", include_str!("../../nv/src/control.nv")),
    ("lang", include_str!("../../nv/src/lang.nv")),
    ("prelude", include_str!("../../nv/src/prelude.nv")),
];

const MANIFEST: &str = include_str!("../../nv/package.nv");

/// Paths of the bundled sources in the checkout that built this binary.
///
/// Analysis treats a package file at one of these paths as the bundled module it defines, so the
/// `nv` package can be edited in place.
const DEVELOPMENT_PATHS: &[&str] = &[
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/op.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/num.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/core.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/text.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/collections.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/outcome.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/fs.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/control.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/prelude.nv"),
];

/// One module of the bundled `nv` package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledSource {
    /// Module name inside `nv`, such as `num`.
    pub module: &'static str,
    /// Path relative to the package root, such as `src/num.nv`.
    pub relative_path: &'static str,
    pub text: &'static str,
    /// Where the source lived in the checkout that built this binary. The file may have changed
    /// or may not exist on this machine.
    pub development_path: &'static Path,
}

/// The `nv` package compiled into this binary.
pub struct BundledPackage {
    /// The `package.nv` manifest text.
    pub manifest: &'static str,
    pub sources: Vec<BundledSource>,
}

const RELATIVE_PATHS: &[&str] = &[
    "src/op.nv",
    "src/num.nv",
    "src/core.nv",
    "src/text.nv",
    "src/collections.nv",
    "src/outcome.nv",
    "src/fs.nv",
    "src/control.nv",
    "src/lang.nv",
    "src/prelude.nv",
];

pub(crate) fn bundled_source(module: usize) -> Option<BundledSource> {
    let (name, text) = *SOURCES.get(module)?;
    Some(BundledSource {
        module: name,
        relative_path: RELATIVE_PATHS[module],
        text,
        development_path: Path::new(DEVELOPMENT_PATHS[module]),
    })
}

/// The bundled `nv` package, for hosts that present its sources as files.
pub fn bundled_package() -> BundledPackage {
    BundledPackage {
        manifest: MANIFEST,
        sources: (0..SOURCES.len()).filter_map(bundled_source).collect(),
    }
}

/// Parsed bundled modules, owned by one analysis rather than shared process-wide.
pub(crate) struct CoreLibrary {
    parsed: Vec<ParsedSource>,
}

impl CoreLibrary {
    /// Parse the bundled modules.
    ///
    /// # Panics
    ///
    /// Panics when a bundled module does not parse cleanly, which is a build defect.
    pub(crate) fn parse() -> Self {
        let parsed = SOURCES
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
            .collect();
        Self { parsed }
    }

    pub(crate) fn input(&self, module: usize) -> Option<(&ParsedSource, &'static str)> {
        Some((self.parsed.get(module)?, SOURCES[module].1))
    }

    pub(crate) fn asts(&self) -> Vec<SourceFile> {
        self.parsed
            .iter()
            .zip(SOURCES)
            .map(|(parsed, (_, text))| parsed.ast(text))
            .collect()
    }
}

/// The default integer and fractional literal types declared by the bundled prelude.
pub(super) fn literal_defaults(asts: &[SourceFile]) -> (Name, Name) {
    let (integer, fraction) = asts
        .iter()
        .find_map(|ast| ast.literal_defaults.as_ref())
        .expect("nv prelude declares literal defaults");
    (integer.text, fraction.text)
}

pub(super) fn annotation<'t>(annotations: &'t [Annotation], name: &str) -> Option<&'t str> {
    annotations
        .iter()
        .find(|item| item.name.text == name)
        .map(|item| {
            item.content
                .text
                .strip_prefix('"')
                .and_then(|text| text.strip_suffix('"'))
                .unwrap_or(&item.content.text)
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
    annotations: &[Annotation],
    allowed_compiler_attributes: &[&str],
    model: &mut super::model::SemanticModel,
) {
    let mut doc_seen = false;
    for annotation in annotations {
        let invalid = if is_doc_attribute(annotation.name.text.as_str()) {
            if std::mem::replace(&mut doc_seen, true) {
                Some("a declaration has at most one documentation attribute")
            } else if !annotation.markdown {
                Some("expected a Markdown literal such as `#:md(\"Description\")` for `meta::doc`")
            } else {
                None
            }
        } else if !allowed_compiler_attributes.contains(&annotation.name.text.as_str()) {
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
        } else if let Some(span) = super::literals::string_escape_error(&annotation.content.text) {
            model.diagnostics.push(crate::Diagnostic {
                code: "nv::syntax::string_escape",
                message: "invalid string escape".into(),
                span: annotation.content.span.start + span.start
                    ..annotation.content.span.start + span.end,
            });
        }
    }
}

pub(super) fn documentation(annotations: &[Annotation]) -> Option<String> {
    let annotation = annotations
        .iter()
        .find(|item| is_doc_attribute(item.name.text.as_str()) && item.markdown)?;
    let text = annotation.content.text.as_str();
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

/// The bundled module defined by a file at `path`, if `path` is a known copy of the bundle.
///
/// Known copies are the checkout that built this binary and editor copies laid out as
/// `.../nieve/core/<build>/src/<module>.nv`. Recognition is by path only, so analysis stays free of
/// environment and filesystem reads.
pub(crate) fn module_at_path(path: &Path) -> Option<usize> {
    DEVELOPMENT_PATHS
        .iter()
        .position(|file| path == Path::new(file))
        .or_else(|| cached_module(path))
}

fn cached_module(path: &Path) -> Option<usize> {
    let mut components = path.iter().rev();
    let file = components.next()?.to_str()?;
    let module = RELATIVE_PATHS
        .iter()
        .position(|relative| relative.strip_prefix("src/") == Some(file))?;
    let src = components.next()?;
    let _build = components.next()?;
    let core = components.next()?;
    let nieve = components.next()?;
    (src == "src" && core == "core" && nieve == "nieve").then_some(module)
}

pub(super) fn valid_hook(hook: Option<&str>, function: &super::model::FunctionInfo) -> bool {
    let types: Vec<_> = function
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.label.as_ref().map(Name::as_str),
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{RELATIVE_PATHS, SOURCES, bundled_package, module_at_path};

    #[test]
    fn recognizes_development_and_cached_copies_by_path() {
        let numeric = SOURCES.iter().position(|(name, _)| *name == "num");
        let source = bundled_package()
            .sources
            .into_iter()
            .find(|source| source.module == "num")
            .unwrap();
        assert_eq!(module_at_path(source.development_path), numeric);
        assert_eq!(
            module_at_path(Path::new(
                "/home/user/.cache/nieve/core/0.0.0-0123456789abcdef/src/num.nv"
            )),
            numeric
        );
        assert_eq!(
            module_at_path(Path::new("/home/user/.cache/other/core/1/src/num.nv")),
            None
        );
        assert_eq!(module_at_path(Path::new("/project/src/num.nv")), None);
        assert_eq!(RELATIVE_PATHS.len(), SOURCES.len());
    }

    #[test]
    fn each_analysis_parses_its_own_core_library() {
        let first = super::CoreLibrary::parse();
        let second = super::CoreLibrary::parse();
        let (first, _) = first.input(0).unwrap();
        let (second, _) = second.input(0).unwrap();
        assert!(!std::ptr::eq(first, second));
        assert_eq!(first.syntax_tree(), second.syntax_tree());
    }
}
