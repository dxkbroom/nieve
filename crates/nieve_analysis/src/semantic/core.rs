use std::path::Path;

pub(crate) use nieve_core_lib::SOURCES;
use nieve_core_lib::{DEVELOPMENT_PATHS, MANIFEST, RELATIVE_PATHS};

use crate::{
    Code,
    ast::{Annotation, AnnotationContent},
};
#[cfg(test)]
use crate::{ParsedSource, ast::SourceFile, parse};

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

/// Parsed bundled modules for tests. Production analysis reuses the high-durability trees from
/// [`crate::db::load_core`] via `core_types` instead of parsing again.
#[cfg(test)]
pub(crate) struct CoreLibrary {
    parsed: Vec<ParsedSource>,
}

#[cfg(test)]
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

pub(super) fn annotation<'t>(annotations: &'t [Annotation], name: &str) -> Option<&'t str> {
    let item = annotations.iter().find(|item| item.name.text == name)?;
    let AnnotationContent::String(value) = &item.content else {
        return None;
    };
    value.text.strip_prefix('"')?.strip_suffix('"')
}

use super::model::SemanticModel;
pub(super) const TYPE_ATTRIBUTES: &[&str] = &["compiler::primitive", "compiler::lang"];
pub(super) const INTRINSIC_ATTRIBUTES: &[&str] = &["compiler::intrinsic"];

pub(super) fn check_annotations(
    annotations: &[Annotation],
    allowed: &[&str],
    model: &mut SemanticModel,
) {
    check_documentation(annotations, model);
    for annotation in annotations {
        let name = annotation.name.text.as_str();
        if model
            .doc_attribute
            .as_ref()
            .is_some_and(|doc| doc.signature.matches(annotation))
        {
            continue;
        }
        if !TYPE_ATTRIBUTES.contains(&name) && !INTRINSIC_ATTRIBUTES.contains(&name) {
            continue;
        }
        let invalid = if !allowed.contains(&name) {
            Some("attribute is not supported on this declaration")
        } else if !matches!(annotation.content, AnnotationContent::String(_)) {
            Some("a compiler hook name must be a string")
        } else {
            None
        };
        if let Some(message) = invalid {
            model
                .diagnostics
                .push(Code::Annotation.diagnostic(message, annotation.name.span.clone()));
        } else if let AnnotationContent::String(value) = &annotation.content {
            check_annotation_escape(value, model);
        }
    }
}

pub(super) fn check_documentation(annotations: &[Annotation], model: &mut SemanticModel) {
    if annotations.is_empty() {
        return;
    }
    let Some(doc) = model.doc_attribute.clone() else {
        return;
    };
    for annotation in annotations
        .iter()
        .filter(|item| doc.signature.matches(item))
        .skip(1)
    {
        model.report(
            Code::Annotation,
            "a declaration has at most one documentation attribute".into(),
            annotation.name.span.clone(),
        );
    }
}

fn check_annotation_escape(value: &crate::ast::Literal, model: &mut SemanticModel) {
    if let Some(error) = super::literals::literal_error(&value.text) {
        model.report(
            error.code,
            error.message,
            value.span.start + error.range.start..value.span.start + error.range.end,
        );
    }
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
    RELATIVE_PATHS.iter().position(|relative| {
        let suffix = Path::new(relative);
        if !path.ends_with(suffix) {
            return false;
        }
        path.ancestors()
            .nth(suffix.components().count())
            .and_then(Path::parent)
            .is_some_and(|parent| parent.ends_with("nieve/core"))
    })
}

pub(super) fn is_contract_constructor(function: &crate::ast::Function) -> bool {
    function.body.is_none()
        && matches!(
            annotation(&function.annotations, "compiler::intrinsic"),
            Some("contract.is" | "contract.negated")
        )
}

/// Callables with compiler or host implementations have no Nieve body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BodylessKind {
    Intrinsic,
    Host,
}

pub(super) fn bodyless_kind(
    function: &crate::ast::Function,
    intrinsics: bool,
    host: bool,
) -> Option<BodylessKind> {
    if function.body.is_some() {
        return None;
    }
    if let Some(name) = annotation(&function.annotations, "compiler::intrinsic") {
        return (intrinsics && nieve_ir::intrinsic::Intrinsic::declared(name).is_some())
            .then_some(BodylessKind::Intrinsic);
    }
    host.then_some(BodylessKind::Host)
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use std::path::Path;

    #[test]
    fn intrinsic_names_are_sorted_for_lookup() {
        assert!(
            nieve_ir::intrinsic::Intrinsic::NAMES
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
    }

    use indoc::indoc;

    use super::{RELATIVE_PATHS, SOURCES, bundled_package, module_at_path};
    use crate::test_support::Analyzed;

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
    fn the_test_core_library_helper_parses_independently() {
        // Production `core_types` reuses `load_core` trees; this helper still owns its parses.
        let first = super::CoreLibrary::parse();
        let second = super::CoreLibrary::parse();
        let (first, second) = (&first.parsed[0], &second.parsed[0]);
        assert!(!std::ptr::eq(first, second));
        assert_eq!(first.syntax_tree(), second.syntax_tree());
    }

    #[test]
    fn an_intrinsic_has_a_declared_signature_and_requires_a_known_hook_and_no_body() {
        assert!(
            nieve_ir::intrinsic::Intrinsic::NAMES
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        let mut analyzed = Analyzed::source("");
        analyzed.edit_bundled(|source| {
            if !source.contains("pub fn try<T, effect E>(") {
                return source.to_owned();
            }
            source.to_owned()
                + indoc! {r#"
                    #[compiler::intrinsic("int64.add")]
                    fn declared(_ count: Int) -> Int;

                    #[compiler::intrinsic("invalid.hook")]
                    fn unknown() -> Int;

                    #[compiler::intrinsic("int64.add")]
                    fn with_body() -> Int { 1 }
                "#}
        });
        let diagnostics = analyzed
            .analysis()
            .diagnostics(analyzed.file("src/control.nv"));
        let codes: Vec<_> = diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect();
        assert_eq!(codes, [Code::InvalidIntrinsic, Code::Annotation]);
    }
}
