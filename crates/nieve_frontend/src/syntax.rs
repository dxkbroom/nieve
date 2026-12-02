mod argument_label;
pub mod ast;
mod call;
mod folding;
mod highlight;
mod inlay;
mod recovery;
mod selection;
mod signature_help;
mod symbol;
mod tree;

pub use folding::{Fold, FoldKind};
pub use highlight::{Highlight, HighlightKind};
pub use inlay::ParameterTypeHint;
pub use signature_help::{CallSignature, CallSignatureHelp};
pub use symbol::{Completion, CompletionEdit};

use tree_sitter::{Parser, Tree};

use crate::Diagnostic;
use crate::documentation::{self, Topic};
use crate::semantic::{self, SemanticModel, Symbol};

pub struct KeywordDocumentation {
    pub topic: &'static Topic,
    pub span: std::ops::Range<usize>,
}

#[derive(Clone)]
pub struct ParsedSource {
    tree: Tree,
}

impl ParsedSource {
    pub fn syntax_tree(&self) -> String {
        self.tree.root_node().to_sexp()
    }

    pub fn pretty_tree(&self, source: &str) -> String {
        tree::pretty(self.tree.root_node(), source)
    }

    pub fn ast<'a>(&self, source: &'a str) -> ast::SourceFile<'a> {
        ast::lower(self.tree.root_node(), source)
    }

    pub fn highlights(&self, source: &str) -> Vec<Highlight> {
        highlight::collect(self.tree.root_node(), source)
    }

    pub fn parameter_type_hints<'a>(&self, source: &'a str) -> Vec<ParameterTypeHint<'a>> {
        inlay::collect(self.tree.root_node(), source, &self.semantic(source))
    }

    pub fn folding_ranges(&self, source: &str) -> Vec<Fold> {
        folding::collect(self.tree.root_node(), source)
    }

    pub fn selection_ranges(&self, offset: usize) -> Vec<std::ops::Range<usize>> {
        selection::ranges(self.tree.root_node(), offset)
    }

    pub fn call_signature<'a>(
        &self,
        source: &'a str,
        offset: usize,
    ) -> Option<CallSignatureHelp<'a>> {
        signature_help::at(
            self.tree.root_node(),
            source,
            offset,
            &self.semantic(source),
        )
    }

    pub fn completions<'a>(&self, source: &'a str, offset: usize) -> Vec<Completion<'a>> {
        symbol::completions(
            self.tree.root_node(),
            source,
            offset,
            &self.semantic(source),
        )
    }

    /// Resolve declarations and references for this source file.
    pub fn semantic<'a>(&self, source: &'a str) -> SemanticModel<'a> {
        semantic::analyze(&[(&self.ast(source), source)]).remove(0)
    }

    /// Report syntax errors, or semantic errors when the syntax is sound.
    pub fn diagnostics(&self, source: &str) -> Vec<Diagnostic> {
        let mut diagnostics = self.syntax_diagnostics();
        if diagnostics.is_empty() {
            diagnostics.extend(self.semantic(source).diagnostics().iter().cloned());
        }
        diagnostics
    }

    pub(crate) fn syntax_diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        recovery::collect_diagnostics(self.tree.root_node(), &mut diagnostics);
        diagnostics
    }

    pub fn symbol_at<'a>(&self, source: &'a str, offset: usize) -> Option<Symbol<'a>> {
        self.semantic(source).symbol_at(offset)
    }

    pub fn references_at(
        &self,
        source: &str,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<std::ops::Range<usize>> {
        self.semantic(source)
            .references_at(offset, include_declaration)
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
            "let" => "nv::syntax::let",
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
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_nieve::LANGUAGE.into())
        .map_err(|error| error.to_string())?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| "parser did not produce a syntax tree".to_owned())?;
    Ok(ParsedSource { tree })
}
