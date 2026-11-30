mod argument_label;
pub mod ast;
mod call;
mod highlight;
mod inlay;
mod recovery;
mod symbol;
mod tree;

pub use highlight::{Highlight, HighlightKind};
pub use inlay::ParameterTypeHint;
pub use symbol::{Completion, CompletionEdit, Symbol, SymbolKind};

use tree_sitter::{Parser, Tree};

use crate::Diagnostic;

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
        inlay::collect(self.tree.root_node(), source)
    }

    pub fn completions<'a>(&self, source: &'a str, offset: usize) -> Vec<Completion<'a>> {
        symbol::completions(self.tree.root_node(), source, offset)
    }

    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        recovery::collect_diagnostics(self.tree.root_node(), &mut diagnostics);
        diagnostics
    }

    pub fn symbol_at<'a>(&self, source: &'a str, offset: usize) -> Option<Symbol<'a>> {
        symbol::at(self.tree.root_node(), source, offset)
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
