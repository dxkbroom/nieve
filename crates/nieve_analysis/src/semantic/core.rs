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

const INTRINSIC_NAMES: &[&str] = &[
    "bool.equals",
    "bool.hash",
    "bytes.concat",
    "bytes.decode_utf8",
    "bytes.equals",
    "bytes.from_base64",
    "bytes.from_elements",
    "bytes.from_hex",
    "bytes.hash",
    "bytes.is_base64",
    "bytes.is_hex",
    "bytes.less_than",
    "bytes.slice",
    "char.digit_value",
    "char.equals",
    "char.from_scalar",
    "char.hash",
    "char.is_alphabetic",
    "char.is_ascii",
    "char.is_numeric",
    "char.is_whitespace",
    "char.less_than",
    "char.lower",
    "char.scalar",
    "char.upper",
    "char.utf8_length",
    "collection.clear",
    "collection.concat",
    "collection.contains",
    "collection.from_elements",
    "collection.from_entries",
    "collection.get",
    "collection.get_or_insert",
    "collection.insert",
    "collection.iterator",
    "collection.map_insert",
    "collection.map_remove",
    "collection.next",
    "collection.pop",
    "collection.pop_back",
    "collection.pop_front",
    "collection.push",
    "collection.push_back",
    "collection.push_front",
    "collection.remove_at",
    "collection.set_insert",
    "collection.set_remove",
    "collection.size",
    "context.provide",
    "context.provide_one",
    "contract.is",
    "contract.negated",
    "control.is",
    "control.not",
    "control.throw",
    "control.throw_report",
    "control.try",
    "control.try_report",
    "derive.memberwise",
    "float64.add",
    "float64.divide",
    "float64.equals",
    "float64.less_than",
    "float64.multiply",
    "float64.subtract",
    "format.ends_line",
    "format.float32",
    "format.float32_places",
    "format.float64",
    "format.float64_places",
    "format.integer",
    "format.is_positional",
    "format.markdown_escape",
    "format.pad",
    "format.quote_bytes",
    "format.quote_char",
    "format.quote_string",
    "format.radix",
    "grapheme.is_single",
    "grapheme.of",
    "grapheme.of_checked",
    "grapheme.scalars",
    "grapheme.string",
    "int64.add",
    "int64.checked_add",
    "int64.checked_multiply",
    "int64.checked_subtract",
    "int64.divide",
    "int64.equals",
    "int64.hash",
    "int64.less_than",
    "int64.multiply",
    "int64.subtract",
    "int64.wrapping_add",
    "int64.wrapping_multiply",
    "int64.wrapping_subtract",
    "literal.decode_bytes",
    "literal.decode_char",
    "literal.decode_text",
    "literal.float32_value",
    "literal.float64_value",
    "literal.integer_fits",
    "literal.integer_value",
    "markdown.plain",
    "option.is_none",
    "option.is_some",
    "option.map",
    "option.or_throw",
    "option.unwrap_or",
    "reflect.attributes",
    "reflect.field_attributes",
    "reflect.fields",
    "reflect.get",
    "reflect.is_variant",
    "reflect.items_with",
    "reflect.type_name",
    "reflect.variants",
    "report.attach",
    "report.attach_opaque",
    "report.change_context",
    "report.error",
    "report.new",
    "resource.find",
    "resource.module",
    "resource.read",
    "result.map",
    "result.map_err",
    "result.or_throw",
    "result.or_throw_report",
    "result.unwrap_or",
    "string.byte_count",
    "string.bytes",
    "string.char_count",
    "string.chars",
    "string.concat",
    "string.contains",
    "string.end_index",
    "string.ends_with",
    "string.equals",
    "string.find",
    "string.find_last",
    "string.grapheme_count",
    "string.graphemes",
    "string.hash",
    "string.is_empty",
    "string.less_than",
    "string.lines",
    "string.lower",
    "string.normalize",
    "string.replace",
    "string.slice",
    "string.split",
    "string.start_index",
    "string.starts_with",
    "string.trim",
    "string.trim_end",
    "string.trim_start",
    "string.upper",
    "string_builder.append",
    "string_builder.append_char",
    "string_builder.build",
    "string_builder.byte_count",
    "string_builder.clear",
    "string_builder.is_empty",
    "string_builder.new",
    "string_index.equals",
    "string_index.less_than",
    "test.assert",
    "test.assert_eq",
    "test.assert_ne",
    "test.check",
    "test.check_eq",
    "test.check_ne",
    "test.expect_throws",
    "test.fail",
    "type.convert",
    "type.narrow",
    "type.widen",
    "uint64.add",
    "uint64.divide",
    "uint64.equals",
    "uint64.hash_mix",
    "uint64.less_than",
    "uint64.multiply",
    "uint64.subtract",
    "uint8.add",
    "uint8.divide",
    "uint8.equals",
    "uint8.less_than",
    "uint8.multiply",
    "uint8.subtract",
];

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
        return (intrinsics && INTRINSIC_NAMES.binary_search(&name).is_ok())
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
            super::INTRINSIC_NAMES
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
            super::INTRINSIC_NAMES
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        let mut analyzed = Analyzed::source("");
        analyzed.edit_bundled(|source| {
            if !source.contains("pub function try<T, effect E>(") {
                return source.to_owned();
            }
            source.to_owned()
                + indoc! {r#"
                    #[compiler::intrinsic("int64.add")]
                    function declared(_ count: Int) -> Int;

                    #[compiler::intrinsic("invalid.hook")]
                    function unknown() -> Int;

                    #[compiler::intrinsic("int64.add")]
                    function with_body() -> Int { 1 }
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
