use std::ops::Range;
use std::{borrow::Cow, collections::HashMap};

use crate::{Diagnostic, parse};

/// What an identifier occurrence denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    ArgumentLabel,
    Function,
    Parameter,
    Local,
}

/// A declaration or reference resolved by the semantic model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol<'a> {
    pub signature: Cow<'a, str>,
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
    Local(usize),
}

pub(super) struct Declaration<'a> {
    pub(super) id: DeclarationId,
    pub(super) span: Range<usize>,
    pub(super) signature: Cow<'a, str>,
    pub(super) kind: SymbolKind,
}

pub(super) struct Reference {
    pub(super) span: Range<usize>,
    pub(super) target: DeclarationId,
    pub(super) kind: SymbolKind,
}

pub(super) struct Parameter<'a> {
    pub(super) binding: Option<Name<'a>>,
    pub(super) binding_id: Option<DeclarationId>,
    pub(super) label: Option<&'a str>,
    pub(super) label_id: Option<DeclarationId>,
    pub(super) ty: Option<&'a str>,
}

pub(super) struct FunctionInfo<'a> {
    pub(super) parameters: Vec<Parameter<'a>>,
    pub(super) bindings: HashMap<&'a str, Option<usize>>,
    pub(super) return_type: Option<&'a str>,
}

pub(super) struct Local<'a> {
    pub(super) name: &'a str,
    pub(super) visible: Range<usize>,
    pub(super) declaration: usize,
    pub(super) ty: Option<&'a str>,
}

/// Resolved declarations, references and semantic diagnostics for one source file.
pub struct SemanticModel<'a> {
    pub(super) declarations: Vec<Declaration<'a>>,
    pub(super) references: Vec<Reference>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) locals: Vec<Local<'a>>,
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
                signature: declaration.signature.clone(),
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
            signature: declaration.signature.clone(),
            definition: declaration.span.clone(),
            kind: reference.kind,
        })
    }

    pub(crate) fn local_symbols_at(&self, offset: usize) -> impl Iterator<Item = Symbol<'a>> {
        self.visible_locals(offset).map(|local| {
            let declaration = &self.declarations[local.declaration];
            Symbol {
                signature: declaration.signature.clone(),
                definition: declaration.span.clone(),
                kind: SymbolKind::Local,
            }
        })
    }

    pub(crate) fn has_local(&self, name: &str, offset: usize) -> bool {
        self.visible_locals(offset).any(|local| local.name == name)
    }

    pub(super) fn visible_locals(&self, offset: usize) -> impl Iterator<Item = &Local<'a>> {
        self.locals
            .iter()
            .rev()
            .filter(move |local| contains(&local.visible, offset))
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

    /// Return no edit if renaming a local would change which declarations names refer to.
    pub fn rename_spans(
        &self,
        source: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<Range<usize>>> {
        let spans = self.references_at(offset, true);
        if matches!(self.declaration_at(offset), Some(DeclarationId::Local(_))) {
            let mut renamed = String::new();
            let mut end = 0;
            for span in &spans {
                renamed.push_str(&source[end..span.start]);
                renamed.push_str(new_name);
                end = span.end;
            }
            renamed.push_str(&source[end..]);
            let updated = parse(&renamed).ok()?.semantic(&renamed);
            let old_len = spans.first()?.len();
            if self.locals.len() != updated.locals.len()
                || self.references.len() != updated.references.len()
                || self
                    .references
                    .iter()
                    .zip(&updated.references)
                    .any(|(old, new)| {
                        let preceding = spans.partition_point(|edit| edit.end <= old.span.start);
                        let start =
                            old.span.start + preceding * new_name.len() - preceding * old_len;
                        new.span.start != start || old.target != new.target
                    })
            {
                return None;
            }
        }
        Some(spans)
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
