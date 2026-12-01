use std::collections::HashMap;
use std::ops::Range;

use crate::Diagnostic;

/// What an identifier occurrence denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    ArgumentLabel,
    Function,
    Parameter,
}

/// A declaration or reference resolved by the semantic model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol<'a> {
    pub signature: &'a str,
    pub definition: Range<usize>,
    pub kind: SymbolKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Name<'a> {
    pub(super) text: &'a str,
    pub(super) span: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum DeclarationId {
    Function(usize),
    Parameter { function: usize, parameter: usize },
    Label { function: usize, parameter: usize },
}

pub(super) struct Declaration<'a> {
    pub(super) id: DeclarationId,
    pub(super) span: Range<usize>,
    pub(super) signature: &'a str,
    pub(super) kind: SymbolKind,
}

pub(super) struct Reference<'a> {
    pub(super) span: Range<usize>,
    pub(super) target: DeclarationId,
    pub(super) signature: &'a str,
    pub(super) kind: SymbolKind,
}

pub(super) struct Parameter<'a> {
    pub(super) binding: Option<Name<'a>>,
    pub(super) binding_id: Option<DeclarationId>,
    pub(super) label: Option<&'a str>,
    pub(super) label_id: Option<DeclarationId>,
    pub(super) ty: Option<&'a str>,
    pub(super) signature: &'a str,
}

pub(super) struct FunctionInfo<'a> {
    pub(super) parameters: Vec<Parameter<'a>>,
    pub(super) bindings: HashMap<&'a str, Option<usize>>,
    pub(super) return_type: Option<&'a str>,
    pub(super) signature: &'a str,
}

/// Resolved declarations, references and semantic diagnostics for one source file.
pub struct SemanticModel<'a> {
    pub(super) declarations: Vec<Declaration<'a>>,
    pub(super) references: Vec<Reference<'a>>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

impl<'a> SemanticModel<'a> {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Resolve the identifier or label at a byte offset.
    pub fn symbol_at(&self, offset: usize) -> Option<Symbol<'a>> {
        if let Some(declaration) = self
            .declarations
            .iter()
            .find(|declaration| contains(&declaration.span, offset))
        {
            return Some(Symbol {
                signature: declaration.signature,
                definition: declaration.span.clone(),
                kind: declaration.kind,
            });
        }

        let reference = self
            .references
            .iter()
            .find(|reference| contains(&reference.span, offset))?;
        let declaration = self
            .declarations
            .iter()
            .find(|declaration| declaration.id == reference.target)?;
        Some(Symbol {
            signature: reference.signature,
            definition: declaration.span.clone(),
            kind: reference.kind,
        })
    }

    /// Spans that denote the same declaration as the occurrence at `offset`.
    pub fn references_at(&self, offset: usize, include_declaration: bool) -> Vec<Range<usize>> {
        let Some(id) = self.declaration_at(offset) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        if include_declaration
            && let Some(declaration) = self
                .declarations
                .iter()
                .find(|declaration| declaration.id == id)
        {
            spans.push(declaration.span.clone());
        }
        spans.extend(
            self.references
                .iter()
                .filter(|reference| reference.target == id)
                .map(|reference| reference.span.clone()),
        );
        spans.sort_by_key(|span| span.start);
        spans.dedup();
        spans
    }

    fn declaration_at(&self, offset: usize) -> Option<DeclarationId> {
        if let Some(declaration) = self
            .declarations
            .iter()
            .find(|declaration| contains(&declaration.span, offset))
        {
            return Some(declaration.id);
        }
        self.references
            .iter()
            .find(|reference| contains(&reference.span, offset))
            .map(|reference| reference.target)
    }
}

fn contains(span: &Range<usize>, offset: usize) -> bool {
    span.start <= offset && offset < span.end
}
