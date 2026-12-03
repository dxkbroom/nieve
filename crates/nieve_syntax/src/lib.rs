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
mod selection;
mod tree;

pub use completion::{Completion, CompletionEdit, SymbolKind};
pub use folding::{Fold, FoldKind};
pub use highlight::{Highlight, HighlightKind};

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

    pub fn folding_ranges(&self, source: &str) -> Vec<Fold> {
        folding::collect(self.tree.root_node(), source)
    }

    pub fn selection_ranges(&self, offset: usize) -> Vec<std::ops::Range<usize>> {
        selection::ranges(self.tree.root_node(), offset)
    }

    pub fn package_completions(&self, source: &str, offset: usize) -> Vec<Completion<'static>> {
        project::complete(self.tree.root_node(), source, offset)
    }

    /// The `project::*` directives of a manifest, with their single argument.
    pub fn project_directives(&self, source: &str) -> impl Iterator<Item = (&'static str, String)> {
        project::directives(self.tree.root_node(), source)
            .map(|(directive, name, _)| (directive, name))
    }

    /// The `project::*` directives of a manifest, with their argument and its span.
    pub fn project_directive_spans(
        &self,
        source: &str,
    ) -> impl Iterator<Item = (&'static str, String, std::ops::Range<usize>)> {
        project::directives(self.tree.root_node(), source)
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
        attribute::documentation(self.tree.root_node(), source, offset)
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
            "function" => "nv::syntax::function",
            "let" | "var" | "const" => "nv::syntax::let",
            "struct" | "init" => "nv::syntax::struct",
            _ => return project::documentation(token, offset),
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
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_nieve::LANGUAGE.into())
        .map_err(|error| error.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| "parser did not produce a syntax tree".to_owned())?;
    Ok(ParsedSource { tree })
}
