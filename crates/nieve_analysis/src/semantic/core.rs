use nieve_base::Name;
use std::path::Path;

pub(crate) use nieve_core_lib::SOURCES;
use nieve_core_lib::{DEVELOPMENT_PATHS, MANIFEST, RELATIVE_PATHS};

use crate::{
    ParsedSource,
    ast::{Annotation, SourceFile},
    parse,
};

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

pub(crate) use nieve_syntax::attribute::{INTRINSIC_ATTRIBUTES, TYPE_ATTRIBUTES, is_doc_attribute};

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
        Some("option.is_some" | "option.is_none") => (&[(None, "Option<T>")], "Bool"),
        Some("option.unwrap_or") => (&[(None, "Option<T>"), (None, "T")], "T"),
        Some("result.unwrap_or") => (&[(None, "Result<T, E>"), (None, "T")], "T"),
        Some("option.map") => (
            &[(None, "Option<T>"), (None, "function(_ value: T) -> U")],
            "Option<U>",
        ),
        Some("result.map") => (
            &[(None, "Result<T, E>"), (None, "function(_ value: T) -> U")],
            "Result<U, E>",
        ),
        Some("result.map_err") => (
            &[(None, "Result<T, E>"), (None, "function(_ error: E) -> F")],
            "Result<T, F>",
        ),
        Some("option.or_throw") => {
            return types.as_slice()
                == [(None, Some("Option<T>".into())), (None, Some("E".into()))]
                && result.as_deref() == Some("T")
                && function
                    .error_type
                    .as_ref()
                    .is_some_and(|ty| ty.to_string() == "E");
        }
        Some("result.or_throw") => {
            return types.as_slice() == [(None, Some("Result<T, E>".into()))]
                && result.as_deref() == Some("T")
                && function
                    .error_type
                    .as_ref()
                    .is_some_and(|ty| ty.to_string() == "E");
        }
        Some("control.try") => {
            return types.as_slice() == [(None, Some("T".into()))]
                && result.as_deref() == Some("Result<T, E>")
                && function.error_type.is_none();
        }
        Some("control.try_report") => {
            return types.as_slice() == [(None, Some("T".into()))]
                && result.as_deref() == Some("Result<T, Report<E>>")
                && function.error_type.is_none();
        }
        Some("report.new") => (&[(None, "E")], "Report<E>"),
        Some("report.error") => (&[(None, "Report<E>")], "E"),
        Some("report.attach") => (&[(None, "Report<E>"), (None, "String")], "Report<E>"),
        Some("report.attach_opaque") => (&[(None, "Report<E>"), (None, "T")], "Report<E>"),
        Some("report.change_context") => (&[(None, "Report<E>"), (None, "F")], "Report<F>"),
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
        let (first, second) = (&first.parsed[0], &second.parsed[0]);
        assert!(!std::ptr::eq(first, second));
        assert_eq!(first.syntax_tree(), second.syntax_tree());
    }
}
