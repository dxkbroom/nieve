//! CST formatter for Nieve: document IR, comment attachment, and a Wadler printer.
//!
//! Depends only on `nieve_syntax`, so the CLI, LSP and shell can link it without the analyzer.

mod comments;
mod document;
mod format;
mod options;
mod printer;

pub use document::Doc;
pub use options::{FormatOptions, ImportOrder, IndentStyle, LineEnding, TrailingCommas};

use comments::attach;
use format::FormatContext;
use nieve_syntax::parse;

/// Why formatting failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// The file has syntax errors; the formatter refuses to rewrite it.
    SyntaxError,
    /// Tree-sitter could not parse the source at all.
    Parse(String),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SyntaxError => write!(formatter, "refusing to format a file with syntax errors"),
            Self::Parse(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for FormatError {}

/// Format `source` with `options`. Returns the full formatted text (always ends with a newline
/// when non-empty).
pub fn format_source(source: &str, options: &FormatOptions) -> Result<String, FormatError> {
    let parsed = parse(source).map_err(FormatError::Parse)?;
    if parsed.root().has_error() {
        return Err(FormatError::SyntaxError);
    }
    let comments = attach(parsed.root(), source);
    let mut context = FormatContext {
        source,
        options,
        comments,
    };
    let doc = context.format_node(parsed.root());
    Ok(printer::print(&doc, options))
}

/// Format `source` and return whether it already matched the formatted output.
pub fn check_source(source: &str, options: &FormatOptions) -> Result<bool, FormatError> {
    let formatted = format_source(source, options)?;
    Ok(normalized(source) == normalized(&formatted))
}

fn normalized(text: &str) -> String {
    let mut out = text.replace("\r\n", "\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn formats_a_simple_function_idempotently() {
        let source = indoc! {r#"
            function main(  _ x: Int,_ y: Int  ) -> Int {
                x
            }
        "#};
        let once = format_source(source, &FormatOptions::default()).unwrap();
        let twice = format_source(&once, &FormatOptions::default()).unwrap();
        assert_eq!(once, twice);
        assert!(once.contains("function main("));
        assert!(check_source(&once, &FormatOptions::default()).unwrap());
    }

    #[test]
    fn preserves_string_interpolation_holes() {
        let source = indoc! {r#"
            function row(_ index: Int) -> String {
                "\(index) ok"
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(formatted.contains("\\(index)"), "formatted={formatted:?}");
        let again = format_source(&formatted, &FormatOptions::default()).unwrap();
        assert_eq!(formatted, again);
    }

    #[test]
    fn refuses_syntax_errors() {
        let err = format_source("function (", &FormatOptions::default()).unwrap_err();
        assert_eq!(err, FormatError::SyntaxError);
    }

    #[test]
    fn keeps_leading_comments() {
        let source = indoc! {r#"
            // keep me
            function main() -> Int {
                1
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(formatted.starts_with("// keep me\n"), "{formatted:?}");
        assert_eq!(
            format_source(&formatted, &FormatOptions::default()).unwrap(),
            formatted
        );
    }

    #[test]
    fn breaks_long_parameter_lists() {
        let options = FormatOptions {
            line_width: 40,
            ..FormatOptions::default()
        };
        let compact = indoc! {r#"
            function main(_ service: Service, environment: Environment = false, dry_run: Bool = false, verbose: Int = 0) -> Service {
                service
            }
        "#};
        let parsed = nieve_syntax::parse(compact).unwrap();
        assert!(
            !parsed.root().has_error(),
            "{}",
            parsed.pretty_tree(compact)
        );
        let formatted = format_source(compact, &options).unwrap();
        assert!(formatted.contains(",\n"), "{formatted}");
        assert!(formatted.contains("verbose: Int = 0\n"), "{formatted}");
        let again = format_source(&formatted, &options).unwrap();
        assert_eq!(
            formatted, again,
            "not idempotent:\n{formatted}\n---\n{again}"
        );
    }

    #[test]
    fn sorts_scope_imports_with_nv_first() {
        let source = indoc! {r#"
            #![scope::import(sys::io, members: [println])]
            #![scope::import(nv::test, members: [test])]
            function main() -> Int {
                1
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        let nv = formatted.find("nv::test").unwrap();
        let sys = formatted.find("sys::io").unwrap();
        assert!(nv < sys, "{formatted}");
        assert_eq!(
            format_source(&formatted, &FormatOptions::default()).unwrap(),
            formatted
        );
    }

    #[test]
    fn formats_struct_and_enum_members_one_per_line() {
        let source = indoc! {r#"
            struct Point { x: Int, y: Int }
            enum Color { Red, Green, Blue }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(formatted.contains("struct Point {\n"), "{formatted}");
        assert!(formatted.contains("x: Int,\n"), "{formatted}");
        assert!(formatted.contains("enum Color {\n"), "{formatted}");
        assert_eq!(
            format_source(&formatted, &FormatOptions::default()).unwrap(),
            formatted
        );
    }

    #[test]
    fn keeps_arrow_on_the_signature_when_it_fits() {
        let source = indoc! {r#"
            function identity(_ value: Int) -> Int {
                value
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(
            formatted.contains(") -> Int {"),
            "expected `) -> Int {{` on one line, got:\n{formatted}"
        );
    }

    #[test]
    fn formats_pipelines_and_match_arms() {
        let source = indoc! {r#"
            function read(_ input: Option<Int>) -> Int {
                input|>match $$ {.Some(value)->value,.None->0,}
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(formatted.contains("|>"), "{formatted}");
        assert!(formatted.contains(".Some(value) ->"), "{formatted}");
        assert!(formatted.contains(".None -> 0"), "{formatted}");
        assert_eq!(
            format_source(&formatted, &FormatOptions::default()).unwrap(),
            formatted
        );
    }

    #[test]
    fn formats_interpolation_argument_lists() {
        let source = indoc! {r#"
            function row(_ index: Int, _ price: Int) -> String {
                "\(index, width: 4) | \(price)"
            }
        "#};
        let formatted = format_source(source, &FormatOptions::default()).unwrap();
        assert!(formatted.contains("\\(index, width: 4)"), "{formatted}");
        assert!(formatted.contains("\\(price)"), "{formatted}");
        assert_eq!(
            format_source(&formatted, &FormatOptions::default()).unwrap(),
            formatted
        );
    }

    #[test]
    fn breaks_collections_when_narrow() {
        let options = FormatOptions {
            line_width: 20,
            ..FormatOptions::default()
        };
        let source = "function main() -> Vec<Int> {\n    [1, 2, 3, 4, 5, 6]\n}\n";
        let formatted = format_source(source, &options).unwrap();
        assert!(formatted.contains("[\n"), "{formatted}");
        assert!(
            formatted.contains("6,\n") || formatted.contains("6\n"),
            "{formatted}"
        );
        assert_eq!(format_source(&formatted, &options).unwrap(), formatted);
    }
}
