//! Parsing for Nieve: the tree-sitter parse, the owned AST, and syntax-only editor features.
//!
//! Nothing here resolves names or types. Semantic features build on this crate in
//! `nieve_analysis`.

pub mod ast;
pub mod attribute;
mod completion;
mod folding;
mod highlight;
pub mod project;
mod recovery;
mod reparse;
mod selection;
mod tree;

pub use completion::{Completion, CompletionEdit, SymbolKind};
pub use folding::{Fold, FoldKind};
pub use highlight::{Highlight, HighlightKind, TOP_LEVEL_ITEMS, highlight_fragment};
pub use project::{ProjectAnnotation, ProjectPermission};
pub use reparse::same_syntax_shape;

use std::ops::Range;

use nieve_base::Diagnostic;
use nieve_docs::{self as documentation, Topic};
use tree_sitter::{Node, Parser, Tree};

pub struct KeywordDocumentation {
    pub topic: &'static Topic,
    pub span: std::ops::Range<usize>,
}

pub struct BuiltinTypeDocumentation {
    pub signature: String,
    pub description: String,
    pub span: Range<usize>,
}

#[derive(Clone)]
pub struct ParsedSource {
    tree: Tree,
}

impl ParsedSource {
    /// The root of the concrete syntax tree.
    pub fn root(&self) -> Node<'_> {
        self.tree.root_node()
    }

    pub fn syntax_tree(&self) -> String {
        self.tree.root_node().to_sexp()
    }

    pub fn pretty_tree(&self, source: &str) -> String {
        tree::pretty(self.tree.root_node(), source)
    }

    pub fn ast(&self, source: &str) -> ast::SourceFile {
        ast::lower(self.tree.root_node(), source)
    }

    pub fn highlights(&self, source: &str) -> Vec<Highlight> {
        highlight::collect(self.tree.root_node(), source)
    }

    /// Whether the file holds a declaration or inner attribute rather than only an expression.
    pub fn has_top_level_item(&self) -> bool {
        highlight::has_top_level_item(self.tree.root_node())
    }

    pub fn folding_ranges(&self, source: &str) -> Vec<Fold> {
        folding::collect(self.tree.root_node(), source)
    }

    pub fn selection_ranges(&self, offset: usize) -> Vec<std::ops::Range<usize>> {
        selection::ranges(self.tree.root_node(), offset)
    }

    /// The `project::*` directives of a manifest, with their single argument.
    pub fn project_directives(&self, source: &str) -> impl Iterator<Item = (&'static str, String)> {
        self.project_directive_spans(source)
            .map(|(directive, name, _)| (directive, name))
    }

    /// The `project::*` directives of a manifest, with their argument and its span.
    pub fn project_directive_spans(
        &self,
        source: &str,
    ) -> impl Iterator<Item = (&'static str, String, std::ops::Range<usize>)> {
        self.project_annotations(source)
            .map(ProjectAnnotation::into_parts)
    }

    /// Typed annotation data available during package discovery.
    pub fn project_annotations(&self, source: &str) -> impl Iterator<Item = ProjectAnnotation> {
        project::directives(self.tree.root_node(), source)
    }

    /// Invalid declarations in the syntactic package-manifest bootstrap.
    pub fn project_annotation_diagnostics(&self, source: &str) -> Vec<Diagnostic> {
        project::diagnostics(self.tree.root_node(), source)
    }

    /// Report the syntax errors recovered while parsing.
    pub fn syntax_diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        recovery::collect_diagnostics(self.tree.root_node(), &mut diagnostics);
        diagnostics
    }

    pub fn attribute_documentation(
        &self,
        source: &str,
        offset: usize,
    ) -> Option<KeywordDocumentation> {
        project::documentation(self.tree.root_node(), source, offset)
    }

    pub fn keyword_documentation(&self, offset: usize) -> Option<KeywordDocumentation> {
        if offset >= self.tree.root_node().end_byte() {
            return None;
        }
        let token = self
            .tree
            .root_node()
            .descendant_for_byte_range(offset, offset + 1)?;
        let topic = match token.kind() {
            "attribute" => "nv::syntax::attribute",
            "function" | "return" => "nv::syntax::function",
            "for" | "in" | "while" | "break" | "continue" => "nv::syntax::loops",
            "trait" | "effect" | "effects" | "suspend" | "when" => "nv::syntax::traits",
            "give" => "nv::syntax::lambda",
            "defer" => "nv::syntax::defer",
            "let" | "var" | "const" => "nv::syntax::let",
            "struct" | "init" => "nv::syntax::struct",
            "enum" => "nv::syntax::enum",
            "match" => "nv::syntax::match",
            "impl" => "nv::syntax::methods",
            "throws" => "nv::syntax::errors",
            "type" => "nv::syntax::generics",
            "diagnostic" => "nv::syntax::lint",
            "requirement" | "requires" => "nv::syntax::requirements",
            _ => return None,
        };
        if token.is_missing() {
            return None;
        }
        Some(KeywordDocumentation {
            topic: documentation::find(topic)?,
            span: token.byte_range(),
        })
    }
}

pub fn parse(source: &str) -> Result<ParsedSource, String> {
    parse_with(source, None)
}

fn parse_with(source: &str, old: Option<&Tree>) -> Result<ParsedSource, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_nieve::LANGUAGE.into())
        .map_err(|error| error.to_string())?;
    let tree = parser
        .parse(source, old)
        .ok_or_else(|| "parser did not produce a syntax tree".to_owned())?;
    Ok(ParsedSource { tree })
}

impl ParsedSource {
    /// Parse `new_text`, which is `old_text` with `range` replaced by `replacement`, reusing the
    /// unchanged parts of this tree. The result equals a fresh parse of `new_text`.
    ///
    /// Tree-sitter's error recovery depends on which subtrees it reuses, so an incremental parse
    /// of text with syntax errors can recover differently from a fresh one. Check recovered
    /// syntax against a scratch parse of the affected function when its boundaries are intact.
    /// Edits that may affect recovery across items are checked by reparsing the full file.
    ///
    /// `range` must be a valid byte range of `old_text` on character boundaries.
    pub fn reparse(
        &self,
        old_text: &str,
        range: Range<usize>,
        replacement: &str,
        new_text: &str,
    ) -> Result<ParsedSource, String> {
        self.reparse_with_function(old_text, range, replacement, new_text)
            .map(|(parsed, _)| parsed)
    }

    /// Reparse and report the start of the only changed top-level function, when the edit and
    /// the parser's changed ranges are contained within its intact body.
    pub fn reparse_with_function(
        &self,
        old_text: &str,
        range: Range<usize>,
        replacement: &str,
        new_text: &str,
    ) -> Result<(ParsedSource, Option<usize>), String> {
        let point = |text: &str, offset: usize| {
            let before = &text[..offset];
            let row = before.matches('\n').count();
            let column = offset - before.rfind('\n').map_or(0, |newline| newline + 1);
            tree_sitter::Point { row, column }
        };
        let new_end = range.start + replacement.len();
        let mut tree = self.tree.clone();
        tree.edit(&tree_sitter::InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: new_end,
            start_position: point(old_text, range.start),
            old_end_position: point(old_text, range.end),
            new_end_position: point(new_text, new_end),
        });
        let parsed = parse_with(new_text, Some(&tree))?;
        if parsed.root().has_error()
            && !reparse::verified_function_recovery(self, &parsed, range.clone(), new_end, new_text)
        {
            return parse_with(new_text, None).map(|parsed| (parsed, None));
        }
        let confined = reparse::contained_function(self, &parsed, &range, new_end)
            .filter(|function| {
                tree.changed_ranges(&parsed.tree).all(|changed| {
                    function.start_byte() <= changed.start_byte
                        && changed.end_byte <= function.end_byte()
                })
            })
            .map(|function| function.start_byte());
        Ok((parsed, confined))
    }
}

#[cfg(test)]
mod reparse_tests {
    use super::parse;

    /// A small deterministic generator, so failures reproduce.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, bound: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) as usize) % bound.max(1)
        }
    }

    fn boundary(text: &str, mut offset: usize) -> usize {
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn files(directory: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "nv") {
                out.push(path);
            }
        }
    }

    #[test]
    fn incremental_reparses_match_fresh_parses() {
        let mut paths = Vec::new();
        files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples"),
            &mut paths,
        );
        paths.sort();
        let snippets = [
            "",
            "x",
            " ",
            "\n",
            "{",
            "}",
            "(",
            ")",
            "let a: Int = 1;\n",
            "function f() -> Int { 1 }\n",
            "\"text\"",
            "// note\n",
            "é",
            ",",
            ":",
            "throws ",
            "match ",
        ];
        let mut edits = 0;
        // Several seeds, each walking every example, so a change to the examples cannot hide a
        // divergence by shifting the one random sequence.
        for seed in [7, 11, 13, 17, 19, 23, 29, 31] {
            let mut random = Lcg(seed);
            for path in &paths {
                let mut text = std::fs::read_to_string(path).unwrap();
                let mut parsed = parse(&text).unwrap();
                for _ in 0..40 {
                    let start = boundary(&text, random.next(text.len() + 1));
                    let end = boundary(&text, (start + random.next(12)).min(text.len())).max(start);
                    let replacement = snippets[random.next(snippets.len())];
                    let mut updated = text.clone();
                    updated.replace_range(start..end, replacement);
                    parsed = parsed
                        .reparse(&text, start..end, replacement, &updated)
                        .unwrap();
                    text = updated;
                    let fresh = parse(&text).unwrap();
                    assert_eq!(
                        (
                            parsed.syntax_tree(),
                            parsed.pretty_tree(&text),
                            parsed.syntax_diagnostics()
                        ),
                        (
                            fresh.syntax_tree(),
                            fresh.pretty_tree(&text),
                            fresh.syntax_diagnostics()
                        ),
                        "seed {seed}, {}: after replacing {start}..{end} with {replacement:?}",
                        path.display()
                    );
                    edits += 1;
                }
            }
        }
        assert!(edits > 10_000, "{edits}");
    }
}
