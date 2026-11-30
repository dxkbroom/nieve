mod recovery;
mod symbol;

pub use symbol::Symbol;

use tree_sitter::{Parser, Tree};

use crate::Diagnostic;

pub struct ParsedSource {
    tree: Tree,
}

impl ParsedSource {
    pub fn syntax_tree(&self) -> String {
        self.tree.root_node().to_sexp()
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
