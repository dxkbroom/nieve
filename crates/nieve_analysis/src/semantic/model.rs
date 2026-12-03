use std::{borrow::Cow, collections::HashMap};
use std::{ops::Range, sync::Arc};

use nieve_base::Name;

pub(crate) use super::def_key::{BodyKey, DefKey, FunctionKey, ItemKey, ItemKind};
use super::types::Type;
use crate::ast::BindingKind;
use crate::syntax::SourceAnalysis as _;
use crate::{Diagnostic, parse};

pub use nieve_syntax::SymbolKind;

/// A declaration or reference resolved by the semantic model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub signature: Cow<'static, str>,
    pub definition: Range<usize>,
    pub kind: SymbolKind,
    pub documentation: Option<String>,
    pub origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpannedName {
    pub(super) text: Name,
    pub(super) span: Range<usize>,
}

#[derive(Clone)]
pub(super) struct Declaration {
    pub(super) id: DefKey,
    pub(super) span: Range<usize>,
    pub(super) signature: Cow<'static, str>,
    pub(super) kind: SymbolKind,
}

#[derive(Clone)]
pub(super) struct Reference {
    pub(super) span: Range<usize>,
    pub(super) target: DefKey,
    pub(super) kind: SymbolKind,
}

pub(super) struct Parameter {
    pub(super) binding: Option<SpannedName>,
    pub(super) binding_id: Option<DefKey>,
    pub(super) label: Option<Name>,
    pub(super) label_id: Option<DefKey>,
    pub(super) ty: Option<Type>,
    pub(super) signature_prefix: String,
    pub(super) signature_suffix: String,
    pub(super) has_default: bool,
    pub(super) default_type: std::sync::Mutex<Option<Type>>,
}

pub(super) struct FunctionInfo {
    pub(super) id: usize,
    pub(super) public: bool,
    pub(super) type_parameters: Vec<Name>,
    pub(super) parameters: Vec<Parameter>,
    pub(super) bindings: HashMap<Name, Option<usize>>,
    pub(super) return_type: Option<Type>,
    pub(super) owner: Option<usize>,
    pub(super) definition: DefKey,
    /// Owner of the locals declared in this callable's bodies.
    pub(super) body: BodyKey,
    pub(super) error_type: Option<Type>,
}

impl FunctionInfo {
    /// The key of a declared callable; `None` for struct builders and file-level bodies.
    pub(super) fn key(&self) -> Option<FunctionKey> {
        match (self.definition, self.body) {
            (DefKey::Function(key), BodyKey::Function(_)) => Some(key),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Local {
    pub(super) key: DefKey,
    pub(super) name: Name,
    pub(super) visible: Range<usize>,
    pub(super) declaration: usize,
    pub(super) ty: Option<Type>,
    pub(super) kind: BindingKind,
    pub(super) show_type_hint: bool,
}

#[derive(Clone)]
pub(crate) struct ResolvedCall {
    pub(super) target: super::effects::CallTarget,
    pub(crate) span: Range<usize>,
    pub(crate) signature: String,
    pub(crate) parameters: Vec<String>,
    pub(crate) slots: Vec<usize>,
    pub(crate) implicit_receiver: bool,
}

#[derive(Clone)]
pub(crate) struct CallableSignature {
    pub(crate) label: String,
    pub(crate) parameters: Vec<CallableParameter>,
    pub(crate) field_order: bool,
}

#[derive(Clone)]
pub(crate) struct CallableParameter {
    pub(crate) label: Option<Name>,
    pub(crate) signature: String,
    pub(crate) has_default: bool,
}

/// Resolved declarations, references and semantic diagnostics for one source file.
#[derive(Clone)]
pub struct SemanticModel {
    pub(super) declarations: Vec<Declaration>,
    pub(super) documentation: HashMap<DefKey, String>,
    pub(super) provenance: HashMap<DefKey, String>,
    pub(super) references: Vec<Reference>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) locals: Vec<Local>,
    pub(super) calls: Vec<ResolvedCall>,
    pub(crate) operations: Vec<Name>,
    pub(crate) visible_callables: Vec<(usize, usize)>,
    pub(crate) visible_structs: Vec<(usize, usize)>,
    pub(crate) record_expressions: Vec<(usize, usize)>,
    pub(crate) fields: Arc<[Vec<FieldSymbol>]>,
    pub(crate) callable_signatures: HashMap<Name, Vec<CallableSignature>>,
    pub(super) effects: Vec<super::effects::Effect>,
    /// Every callable that code names, whether it calls it or uses it as a value, with the
    /// declared callable whose body or parameter default names it (`None` for file-level code
    /// such as constants). Unlike `effects`, this includes unreachable code: host capability
    /// checks read it, and naming a function is enough to call it later.
    pub(super) function_uses: Vec<(Option<usize>, usize)>,
    pub(super) inferred_throws: Vec<InferredThrows>,
    pub(super) call_fixes: Vec<CallFix>,
    /// Bundled type declarations and literal defaults for this analysis.
    pub(super) core: Arc<super::CoreTypes>,
}

#[derive(Clone)]
pub struct CallFix {
    pub diagnostic: Diagnostic,
    pub edits: Vec<(Range<usize>, String)>,
    pub label: String,
}

#[derive(Clone)]
pub struct InferredThrows {
    pub offset: usize,
    pub label: String,
}

#[derive(Clone)]
pub(crate) struct FieldSymbol {
    pub(crate) name: Name,
    pub(crate) signature: String,
}
impl SemanticModel {
    /// Rewrite every byte position, for results computed in other coordinates. `map` takes the
    /// file a position belongs to, since visible callables and structs point into other files.
    pub(crate) fn map_positions(&mut self, file: usize, map: &dyn Fn(usize, usize) -> usize) {
        let position = |offset: &mut usize| *offset = map(file, *offset);
        let range = |span: &mut Range<usize>| {
            span.start = map(file, span.start);
            span.end = map(file, span.end);
        };
        self.declarations
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.references
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.diagnostics
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.locals
            .iter_mut()
            .for_each(|item| range(&mut item.visible));
        self.calls.iter_mut().for_each(|item| range(&mut item.span));
        self.effects
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        for (offset, _) in &mut self.record_expressions {
            position(offset);
        }
        for throws in &mut self.inferred_throws {
            position(&mut throws.offset);
        }
        for fix in &mut self.call_fixes {
            range(&mut fix.diagnostic.span);
            fix.edits.iter_mut().for_each(|(span, _)| range(span));
        }
        for (owner, offset) in self
            .visible_callables
            .iter_mut()
            .chain(&mut self.visible_structs)
        {
            *offset = map(*owner, *offset);
        }
    }

    /// Append what one body added, as returned by `PackageScope::infer_body`.
    pub(crate) fn append_body(&mut self, body: &SemanticModel) {
        let offset = self.declarations.len();
        self.declarations.extend(body.declarations.iter().cloned());
        self.references.extend(body.references.iter().cloned());
        self.diagnostics.extend(body.diagnostics.iter().cloned());
        self.locals.extend(body.locals.iter().map(|local| Local {
            declaration: local.declaration + offset,
            ..local.clone()
        }));
        self.calls.extend(body.calls.iter().cloned());
        self.effects.extend(body.effects.iter().cloned());
        self.function_uses
            .extend(body.function_uses.iter().copied());
        self.record_expressions
            .extend(body.record_expressions.iter().copied());
        self.call_fixes.extend(body.call_fixes.iter().cloned());
        self.inferred_throws
            .extend(body.inferred_throws.iter().cloned());
        self.documentation.extend(
            body.documentation
                .iter()
                .map(|(key, value)| (*key, value.clone())),
        );
        self.provenance.extend(
            body.provenance
                .iter()
                .map(|(key, value)| (*key, value.clone())),
        );
    }

    /// A stable text rendering of everything analysis produced, for comparing two analyzers.
    #[doc(hidden)]
    pub fn fingerprint(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for item in &self.declarations {
            let _ = writeln!(
                out,
                "declaration {:?} {:?} {:?} {:?}",
                item.id, item.span, item.signature, item.kind
            );
        }
        for item in &self.references {
            let _ = writeln!(
                out,
                "reference {:?} {:?} {:?}",
                item.span, item.target, item.kind
            );
        }
        for item in &self.diagnostics {
            let _ = writeln!(out, "diagnostic {item:?}");
        }
        for item in &self.locals {
            let _ = writeln!(
                out,
                "local {:?} {} {:?} {} {:?} {:?} {}",
                item.key,
                item.name,
                item.visible,
                item.declaration,
                item.ty.as_ref().map(ToString::to_string),
                item.kind,
                item.show_type_hint
            );
        }
        for item in &self.calls {
            let _ = writeln!(
                out,
                "call {} {:?} {:?} {} {:?} {:?} {:?}",
                item.target.id,
                item.span,
                item.signature,
                item.implicit_receiver,
                item.parameters,
                item.slots,
                item.target
                    .substitutions
                    .iter()
                    .map(|ty| ty.as_ref().map(ToString::to_string))
                    .collect::<Vec<_>>()
            );
        }
        for (owner, target) in &self.function_uses {
            let _ = writeln!(out, "use {owner:?} {target}");
        }
        for item in &self.effects {
            let _ = writeln!(
                out,
                "effect {:?} {} {:?} {}",
                item.caller, item.target.id, item.span, item.delegation
            );
        }
        for item in &self.inferred_throws {
            let _ = writeln!(out, "throws {} {}", item.offset, item.label);
        }
        for item in &self.call_fixes {
            let _ = writeln!(
                out,
                "fix {:?} {:?} {}",
                item.diagnostic, item.edits, item.label
            );
        }
        let mut documentation: Vec<_> = self.documentation.iter().collect();
        documentation.sort_by_key(|(key, _)| **key);
        let mut provenance: Vec<_> = self.provenance.iter().collect();
        provenance.sort_by_key(|(key, _)| **key);
        let mut signatures: Vec<_> = self
            .callable_signatures
            .iter()
            .map(|(name, items)| {
                let items: Vec<_> = items
                    .iter()
                    .map(|item| {
                        let parameters: Vec<_> = item
                            .parameters
                            .iter()
                            .map(|parameter| {
                                (parameter.label, &parameter.signature, parameter.has_default)
                            })
                            .collect();
                        format!("{} {parameters:?} {}", item.label, item.field_order)
                    })
                    .collect();
                format!("{name} {items:?}")
            })
            .collect();
        signatures.sort();
        let fields: Vec<_> = self
            .fields
            .iter()
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| format!("{} {}", field.name, field.signature))
                    .collect::<Vec<_>>()
            })
            .collect();
        let _ = writeln!(
            out,
            "documentation {documentation:?}\nprovenance {provenance:?}\nsignatures {signatures:?}\nfields {fields:?}\noperations {:?}\ncallables {:?}\nstructs {:?}\nrecords {:?}",
            self.operations, self.visible_callables, self.visible_structs, self.record_expressions
        );
        out
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Resolve the identifier or label at a byte offset.
    pub fn symbol_at(&self, offset: usize) -> Option<Symbol> {
        let (id, kind) = self.occurrence_at(offset)?;
        self.symbol_for(id, kind)
            .map(|symbol| self.with_call_signature(offset, symbol))
    }

    pub(crate) fn call_at(&self, offset: usize) -> Option<&ResolvedCall> {
        self.calls.iter().find(|call| contains(&call.span, offset))
    }

    pub(super) fn with_call_signature(&self, offset: usize, mut symbol: Symbol) -> Symbol {
        if let Some(call) = self.call_at(offset) {
            symbol.signature = Cow::Owned(call.signature.clone());
        }
        symbol
    }

    pub(super) fn occurrence_at(&self, offset: usize) -> Option<(DefKey, SymbolKind)> {
        if let Some(declaration) = self
            .declarations
            .iter()
            .find(|declaration| contains(&declaration.span, offset))
        {
            return Some((declaration.id, declaration.kind));
        }

        self.references
            .iter()
            .find(|reference| contains(&reference.span, offset))
            .map(|reference| (reference.target, reference.kind))
    }

    pub(super) fn symbol_for(&self, id: DefKey, kind: SymbolKind) -> Option<Symbol> {
        let declaration = self
            .declarations
            .iter()
            .find(|declaration| declaration.id == id)?;
        Some(Symbol {
            signature: declaration.signature.clone(),
            documentation: self.documentation.get(&id).cloned(),
            origin: self.provenance.get(&id).cloned(),
            definition: declaration.span.clone(),
            kind,
        })
    }

    pub(crate) fn local_symbols_at(&self, offset: usize) -> impl Iterator<Item = Symbol> {
        self.visible_locals(offset).map(|local| {
            let declaration = &self.declarations[local.declaration];
            Symbol {
                signature: declaration.signature.clone(),
                documentation: None,
                origin: None,
                definition: declaration.span.clone(),
                kind: SymbolKind::Local,
            }
        })
    }

    pub(crate) fn has_local(&self, name: &str, offset: usize) -> bool {
        self.visible_locals(offset).any(|local| local.name == name)
    }

    pub(crate) fn constant_symbols(&self) -> impl Iterator<Item = Symbol> {
        self.declarations
            .iter()
            .filter(|declaration| declaration.kind == SymbolKind::Constant)
            .map(|declaration| Symbol {
                signature: declaration.signature.clone(),
                documentation: None,
                origin: None,
                definition: declaration.span.clone(),
                kind: SymbolKind::Constant,
            })
    }

    pub(super) fn visible_locals(&self, offset: usize) -> impl Iterator<Item = &Local> {
        self.locals
            .iter()
            .rev()
            .filter(move |local| contains(&local.visible, offset))
    }

    /// Spans that denote the same declaration as the occurrence at `offset`.
    pub fn references_at(&self, offset: usize, include_declaration: bool) -> Vec<Range<usize>> {
        let Some((id, _)) = self.occurrence_at(offset) else {
            return Vec::new();
        };
        self.references_to(id, include_declaration)
    }

    pub(super) fn references_to(&self, id: DefKey, include_declaration: bool) -> Vec<Range<usize>> {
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

    /// Return no edit if renaming a scoped binding would change name resolution.
    pub fn rename_spans(
        &self,
        source: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<Range<usize>>> {
        let spans = self.references_at(offset, true);
        if matches!(
            self.occurrence_at(offset),
            Some((
                DefKey::Local { .. }
                    | DefKey::Item(ItemKey {
                        kind: ItemKind::Constant,
                        ..
                    })
                    | DefKey::TypeParameter { .. },
                _
            ))
        ) {
            let renamed = renamed_source(source, &spans, new_name);
            let updated = parse(&renamed).ok()?.semantic(&renamed);
            let renamed_keys = renamed_keys([(self, &updated)]);
            if !self.same_resolution(&updated, &spans, new_name.len(), &renamed_keys) {
                return None;
            }
        }
        Some(spans)
    }

    pub(super) fn same_resolution(
        &self,
        updated: &SemanticModel,
        spans: &[Range<usize>],
        new_len: usize,
        renamed_keys: &HashMap<DefKey, DefKey>,
    ) -> bool {
        let old_len = spans.first().map_or(0, Range::len);
        let conflicts = |model: &SemanticModel| {
            model
                .diagnostics
                .iter()
                .filter(|diagnostic| {
                    matches!(
                        diagnostic.code,
                        "nv::semantic::import_conflict"
                            | "nv::semantic::duplicate_declaration"
                            | "nv::semantic::duplicate_binding"
                            | "nv::semantic::duplicate_type"
                            | "nv::semantic::duplicate_field"
                            | "nv::semantic::duplicate_type_parameter"
                    )
                })
                .count()
        };
        conflicts(updated) <= conflicts(self)
            && self.locals.len() == updated.locals.len()
            && self.references.len() == updated.references.len()
            && self
                .references
                .iter()
                .zip(&updated.references)
                .all(|(old, new)| {
                    let preceding = spans.partition_point(|edit| edit.end <= old.span.start);
                    let start = old.span.start + preceding * new_len - preceding * old_len;
                    new.span.start == start
                        && renamed_keys.get(&old.target).unwrap_or(&old.target) == &new.target
                })
    }
}

/// Pair each declaration key before a rename with its key after the rename.
///
/// Function keys contain the function's name, so renaming a function (or anything it owns)
/// changes its key. Renaming never adds or removes declarations, so models with the same
/// declaration count line up position by position.
pub(super) fn renamed_keys<'m>(
    models: impl IntoIterator<Item = (&'m SemanticModel, &'m SemanticModel)>,
) -> HashMap<DefKey, DefKey> {
    models
        .into_iter()
        .filter(|(old, new)| old.declarations.len() == new.declarations.len())
        .flat_map(|(old, new)| old.declarations.iter().zip(&new.declarations))
        .filter(|(old, new)| old.id != new.id)
        .map(|(old, new)| (old.id, new.id))
        .collect()
}

pub(super) fn renamed_source(source: &str, spans: &[Range<usize>], new_name: &str) -> String {
    let mut renamed = String::new();
    let mut end = 0;
    for span in spans {
        renamed.push_str(&source[end..span.start]);
        renamed.push_str(new_name);
        end = span.end;
    }
    renamed.push_str(&source[end..]);
    renamed
}

fn contains(span: &Range<usize>, offset: usize) -> bool {
    span.start <= offset && offset < span.end
}
