use std::{borrow::Cow, collections::HashMap};
use std::{ops::Range, sync::Arc};

use nieve_base::Name;

pub(crate) use super::def_key::{BodyKey, DefKey, FunctionKey, ItemKey, ItemKind};
use super::{lang::CallableRole, types::Type};
use crate::ast::BindingKind;
use crate::{Code, Diagnostic};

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
    pub(super) mutable: bool,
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

impl Clone for Parameter {
    fn clone(&self) -> Self {
        Self {
            mutable: self.mutable,
            binding: self.binding.clone(),
            binding_id: self.binding_id,
            label: self.label,
            label_id: self.label_id,
            ty: self.ty.clone(),
            signature_prefix: self.signature_prefix.clone(),
            signature_suffix: self.signature_suffix.clone(),
            has_default: self.has_default,
            default_type: std::sync::Mutex::new(self.default_type()),
        }
    }
}

impl Parameter {
    fn default_type(&self) -> Option<Type> {
        self.default_type.lock().expect("default type lock").clone()
    }
}

impl PartialEq for Parameter {
    fn eq(&self, other: &Self) -> bool {
        self.mutable == other.mutable
            && self.binding == other.binding
            && self.binding_id == other.binding_id
            && self.label == other.label
            && self.label_id == other.label_id
            && self.ty == other.ty
            && self.signature_prefix == other.signature_prefix
            && self.signature_suffix == other.signature_suffix
            && self.has_default == other.has_default
            && self.default_type() == other.default_type()
    }
}

impl Eq for Parameter {}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FunctionInfo {
    pub(crate) phase: crate::ast::CallablePhase,
    pub(super) comptime: bool,
    pub(super) prefers_specific_overload: bool,
    pub(super) public: bool,
    pub(super) type_parameters: Vec<Name>,
    pub(super) effect_parameters: Vec<(Name, super::types::EffectSet)>,
    pub(super) parameters: Vec<Parameter>,
    pub(super) bindings: HashMap<Name, Option<usize>>,
    pub(super) return_type: Option<Type>,
    pub(super) owner: Option<ItemKey>,
    pub(super) definition: DefKey,
    /// Owner of the locals declared in this callable's bodies.
    pub(super) body: BodyKey,
    pub(super) error_type: Option<Type>,
    pub(super) effect_clause: Option<super::types::EffectSet>,
    /// Explicit `requires` clause identities; `None` means the clause was omitted (infer).
    pub(super) requires_clause: Option<Vec<super::def_key::ItemKey>>,
    pub(super) bounds: super::resolve::traits::Bounds,
    pub(super) trait_effect_bound: Option<super::types::EffectSet>,
    pub(super) role: Option<CallableRole>,
    pub(super) const_intrinsic: Option<crate::eval::Intrinsic>,
    pub(crate) contracts: Vec<super::contracts::DeclaredContract>,
}

impl FunctionInfo {
    pub(crate) fn generic_effect(&self, name: Name) -> Option<&super::types::EffectSet> {
        self.effect_parameters
            .iter()
            .find_map(|(parameter, effects)| (*parameter == name).then_some(effects))
    }

    pub(super) fn defers_argument(&self, slot: usize) -> bool {
        self.handles_callback_errors(slot)
            && self.contracts.iter().any(|declaration| {
                matches!(
                    declaration.contract,
                    super::contracts::Contract::CallsInPlace {
                        slot: parameter,
                        count: super::contracts::InvocationCount::ExactlyOnce,
                    } if parameter == slot
                )
            })
            && matches!(self.parameters[slot].ty.as_ref(),
                Some(Type::Function(function)) if function.parameters.is_empty())
    }

    pub(super) fn handles_callback_errors(&self, slot: usize) -> bool {
        let Some(Type::Function(callback)) = self
            .parameters
            .get(slot)
            .and_then(|parameter| parameter.ty.as_ref())
        else {
            return false;
        };
        self.effect_clause.as_ref().is_some_and(|effects| {
            callback
                .effects
                .projections
                .iter()
                .any(|&projection| effects.masks_errors(projection))
        })
    }

    pub(crate) fn promises_compile_time(&self) -> bool {
        self.comptime
    }

    pub(super) fn has_compile_time_body(&self) -> bool {
        self.comptime
            || matches!(
                self.phase,
                crate::ast::CallablePhase::Loader | crate::ast::CallablePhase::Searcher
            )
    }

    pub(crate) fn parameter_reference(&self, name: Name) -> Option<DefKey> {
        self.parameters[*self.bindings.get(&name)?.as_ref()?].binding_id
    }

    /// The key of a declared callable; `None` for struct builders and file-level bodies.
    pub(super) fn key(&self) -> Option<FunctionKey> {
        match (self.definition, self.body) {
            (DefKey::Function(key), BodyKey::Function(_)) => Some(key),
            _ => None,
        }
    }

    pub(super) fn type_parameter_owner(&self) -> Option<FunctionKey> {
        self.owner
            .map(ItemKey::struct_binder)
            .or_else(|| match self.body {
                BodyKey::Item(item) => Some(item.struct_binder()),
                _ => self.key(),
            })
    }

    /// Prepare a declaration for body inference: item-relative parameter binding spans and
    /// signature fragments that do not depend on the file-wide coordinate map.
    pub(crate) fn itemize_parameters(&mut self, map: &dyn Fn(Range<usize>) -> Range<usize>) {
        for parameter in &mut self.parameters {
            if let Some(binding) = &mut parameter.binding {
                let span = binding.span.clone();
                binding.span = map(span);
            }
            parameter.signature_prefix = parameter
                .binding
                .as_ref()
                .map(|binding| format!("{}: ", binding.text))
                .unwrap_or_default();
            parameter.signature_suffix.clear();
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Local {
    pub(super) key: DefKey,
    pub(super) name: Name,
    pub(super) visible: Range<usize>,
    pub(super) declaration: usize,
    pub(super) ty: Option<Type>,
    pub(super) kind: BindingKind,
    pub(super) var_parameter_depth: Option<usize>,
    pub(super) let_keyword: Option<Range<usize>>,
    pub(super) type_annotation: Option<Range<usize>>,
    pub(super) show_type_hint: bool,
}

#[derive(Clone)]
pub(super) struct BlockCutoff {
    pub(super) block: Range<usize>,
    pub(super) reachable_statements: usize,
    pub(super) dead_from: usize,
}

impl Local {
    pub(crate) fn map_visible(&mut self, map: &dyn Fn(Range<usize>) -> Range<usize>) {
        let span = self.visible.clone();
        self.visible = map(span);
        self.let_keyword = self.let_keyword.take().map(map);
        self.type_annotation = self.type_annotation.take().map(map);
    }
}

/// A partial or dynamic call's checked argument layout.
#[derive(Clone)]
pub(super) struct CallableApplication {
    pub(super) span: Range<usize>,
    pub(super) target: Option<BodyKey>,
    pub(super) slots: Vec<usize>,
    pub(super) parameter_count: usize,
    pub(super) mutable: bool,
    pub(super) receiver: bool,
}

#[derive(Clone)]
pub(super) struct CallableValue {
    pub(super) span: Range<usize>,
    pub(super) labels: Vec<Option<Name>>,
    pub(super) mutable: bool,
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

/// One callable's associated effects, indexed by the callable's source span.
pub(crate) type EffectCompletions = (Range<usize>, Vec<(Name, Name)>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AttributeValue {
    pub(crate) attribute: ItemKey,
    pub(crate) span: Range<usize>,
    pub(crate) value: super::constant::ConstValue,
    pub(crate) value_type: Option<Type>,
    pub(crate) retention: AttributeRetention,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AttributeRetention {
    #[default]
    Compile,
    Runtime,
}

fn documentation_text(value: &AttributeValue) -> Option<&str> {
    use super::constant::ConstValue;
    let ConstValue::Record { fields, .. } = &value.value else {
        return None;
    };
    let [(_, text)] = fields.as_slice() else {
        return None;
    };
    match text {
        ConstValue::String(text) => Some(text),
        ConstValue::Record { fields, .. } => match fields.as_slice() {
            [(_, ConstValue::String(markdown))] => Some(markdown),
            _ => None,
        },
        _ => None,
    }
}

/// Resolved declarations, references and semantic diagnostics for one source file.
#[derive(Clone)]
pub struct SemanticModel {
    pub(crate) deferred_attributes: Vec<(super::AttributeTarget, Vec<crate::ast::Annotation>)>,
    pub(super) derive: Option<Box<super::resolve::derive::State>>,
    pub(super) opaque_type_uses: Vec<(Type, Range<usize>, Option<FunctionKey>)>,
    pub(super) literal_calls: HashMap<Range<usize>, super::resolve::LiteralCall>,
    /// The expression whose resolution a check such as an interpolation hole is wrapping, so
    /// that the check does not run on it again.
    pub(super) hooked_expression: Option<Range<usize>>,
    pub(super) entity_values: HashMap<Range<usize>, super::constant::ConstValue>,
    /// Evaluated attribute values and their semantic attachment targets.
    pub(crate) attribute_values: Vec<(DefKey, AttributeValue)>,
    pub(crate) visible_attributes: Vec<super::AttributeCompletion>,
    pub(super) doc_attribute: Option<Arc<super::attributes::DocumentationAttribute>>,
    pub(super) declarations: Vec<Declaration>,
    pub(super) documentation: HashMap<DefKey, String>,
    pub(super) documentation_sources: Vec<(DefKey, DefKey)>,
    pub(super) provenance: HashMap<DefKey, String>,
    pub(super) references: Vec<Reference>,
    /// Import member names recorded at `scope::import` / `members:` sites, with the target they
    /// bind. Used by unused-import lint; not every reference kind is an import.
    pub(super) import_members: Vec<(Range<usize>, DefKey)>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) locals: Vec<Local>,
    pub(super) calls: Vec<ResolvedCall>,
    pub(super) callable_applications: Vec<CallableApplication>,
    pub(super) callable_values: Vec<CallableValue>,
    pub(crate) operations: Vec<Name>,
    pub(crate) visible_callables: Vec<(usize, usize)>,
    pub(crate) visible_structs: Vec<(usize, usize)>,
    pub(crate) effect_completions: Vec<EffectCompletions>,
    pub(crate) member_methods: Vec<(usize, Vec<FieldSymbol>)>,
    pub(crate) record_expressions: Vec<RecordExpression>,
    pub(super) field_signatures: Vec<(Range<usize>, String)>,
    /// Byte offset of `.` in a contextual variant shorthand, with the expected enum.
    pub(crate) enum_shorthands: Vec<(usize, ItemKey)>,
    pub(crate) enum_variants: HashMap<ItemKey, Vec<EnumVariantSymbol>>,
    pub(crate) jump_labels: Vec<(usize, Vec<Name>)>,
    pub(crate) match_patterns: Vec<MatchPatterns>,
    pub(crate) pattern_fields: Vec<PatternFields>,
    pub(super) refinement_calls: Vec<super::resolve::narrowing::RefinementCall>,
    pub(super) place_writes: Vec<DefKey>,
    pub(super) lambda_bodies: Vec<Range<usize>>,
    pub(super) block_cutoffs: Vec<BlockCutoff>,
    pub(super) lambda_gives: Vec<(usize, Type, Range<usize>)>,
    pub(super) crossed_lambdas: Vec<usize>,
    pub(super) cleanup_scopes: Vec<CleanupScope>,
    pub(crate) fields: Arc<HashMap<ItemKey, Vec<FieldSymbol>>>,
    pub(crate) methods: Arc<HashMap<ItemKey, Vec<FieldSymbol>>>,
    pub(crate) callable_signatures: HashMap<Name, Vec<CallableSignature>>,
    /// For each interpolation hole, by the span of the hole, the `interpolate` overloads that
    /// accept its builder and value, without the builder parameter. Completion and signature
    /// help in a hole read these.
    pub(crate) hole_signatures: Vec<(Range<usize>, Vec<CallableSignature>)>,
    pub(super) effects: Vec<super::effects::Effect>,
    /// Call sites inside `calls_in_place` callbacks. They are removed from [`Self::effects`] so
    /// they do not escape to the outer function, but runtime lowering still needs them.
    pub(super) in_place_effects: Vec<super::effects::Effect>,
    /// Every callable that code names, whether it calls it or uses it as a value, with the
    /// declared callable whose body or parameter default names it (`None` for file-level code
    /// such as constants). Unlike `effects`, this includes unreachable code: host capability
    /// checks read it, and naming a function is enough to call it later.
    pub(super) function_uses: Vec<(BodyKey, BodyKey)>,
    /// Requirement lookups (`name()`) recorded for the body that performed them.
    pub(crate) requirement_uses: Vec<(BodyKey, super::def_key::ItemKey)>,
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
pub(crate) struct MatchPatterns {
    pub(crate) offset: usize,
    pub(crate) slots: Vec<(usize, Vec<MatchPattern>)>,
}

#[derive(Clone)]
pub(crate) struct MatchPattern {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) kind: SymbolKind,
    pub(crate) variant: Option<Name>,
}

#[derive(Clone)]
pub(crate) struct RecordExpression {
    pub(crate) offset: usize,
    pub(crate) key: ItemKey,
    pub(crate) specialized_fields: Option<Vec<FieldSymbol>>,
}

#[derive(Clone)]
pub(crate) struct FieldSymbol {
    pub(crate) name: Name,
    pub(crate) signature: String,
}

#[derive(Clone)]
pub(crate) struct EnumVariantSymbol {
    pub(crate) name: Name,
    pub(crate) signature: String,
    /// Positional or named payloads insert `()` so the value can be typed immediately.
    pub(crate) has_payload: bool,
}
#[derive(Clone)]
pub(crate) struct CleanupScope {
    pub(super) span: Range<usize>,
    pub(super) last_in_first_out: Vec<Range<usize>>,
}

#[derive(Clone)]
pub(crate) struct PatternFields {
    pub(crate) offset: usize,
    pub(crate) labels: Vec<(Name, String)>,
}

impl SemanticModel {
    pub(super) fn reference_is_reachable(&self, offset: usize) -> bool {
        !self
            .block_cutoffs
            .iter()
            .any(|cutoff| (cutoff.dead_from..cutoff.block.end).contains(&offset))
    }

    pub(crate) fn evaluated_documentation<'a>(
        &self,
        values: &'a [AttributeValue],
    ) -> Option<&'a str> {
        let key = self.doc_attribute.as_ref()?.key;
        values
            .iter()
            .filter(|value| value.attribute == key)
            .find_map(documentation_text)
    }

    pub(crate) fn read_documentation(&mut self, resolve: impl Fn(DefKey) -> Option<String>) {
        let Some(key) = self.doc_attribute.as_ref().map(|attribute| attribute.key) else {
            return;
        };
        for (owner, value) in &self.attribute_values {
            if value.attribute == key
                && let Some(text) = documentation_text(value)
            {
                self.documentation
                    .entry(*owner)
                    .or_insert_with(|| text.to_owned());
            }
        }
        for &(owner, source) in &self.documentation_sources {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                self.documentation.entry(owner)
                && let Some(text) = resolve(source)
            {
                entry.insert(text);
            }
        }
    }
    pub(crate) fn effect_targets(
        &self,
        caller: BodyKey,
    ) -> impl Iterator<Item = &super::effects::CallTarget> {
        self.effects
            .iter()
            .filter_map(move |effect| (effect.caller == Some(caller)).then_some(&effect.target))
    }

    /// Generated expressions have no source positions in the implementing module.
    pub(crate) fn anchor_derived_body(&mut self, file: usize, anchor: &Range<usize>) {
        self.references.clear();
        self.locals.clear();
        self.map_positions(file, &|_, _| anchor.start);
        for diagnostic in &mut self.diagnostics {
            diagnostic.span = anchor.clone();
        }
        for effect in &mut self.effects {
            effect.span = anchor.clone();
        }
        for effect in &mut self.in_place_effects {
            effect.span = anchor.clone();
        }
    }

    pub(crate) fn derived_field_failures(&self) -> &[(DefKey, Diagnostic)] {
        self.derive
            .as_ref()
            .map_or(&[], |state| state.failures.as_slice())
    }

    pub(crate) fn derived_field_diagnostics(
        &self,
        failures: &[(DefKey, Diagnostic)],
    ) -> Vec<Diagnostic> {
        failures
            .iter()
            .filter_map(|(key, diagnostic)| {
                let declaration = self
                    .declarations
                    .iter()
                    .find(|declaration| declaration.id == *key)?;
                let mut diagnostic = diagnostic.clone();
                diagnostic.span = declaration.span.clone();
                Some(diagnostic)
            })
            .collect()
    }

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
        for (span, _) in &mut self.import_members {
            range(span);
        }
        for (_, attribute) in &mut self.attribute_values {
            range(&mut attribute.span);
        }
        self.diagnostics
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.locals.iter_mut().for_each(|item| {
            range(&mut item.visible);
            if let Some(keyword) = &mut item.let_keyword {
                range(keyword);
            }
            if let Some(annotation) = &mut item.type_annotation {
                range(annotation);
            }
        });
        self.calls.iter_mut().for_each(|item| range(&mut item.span));
        self.callable_applications
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.callable_values
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        for (span, _) in &mut self.hole_signatures {
            range(span);
        }
        self.effects
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        self.in_place_effects
            .iter_mut()
            .for_each(|item| range(&mut item.span));
        for (span, _) in &mut self.effect_completions {
            range(span);
        }
        for (offset, _) in &mut self.member_methods {
            position(offset);
        }
        for record in &mut self.record_expressions {
            position(&mut record.offset);
        }
        for (span, _) in &mut self.field_signatures {
            range(span);
        }
        for (offset, _) in &mut self.enum_shorthands {
            position(offset);
        }
        for cutoff in &mut self.block_cutoffs {
            range(&mut cutoff.block);
            position(&mut cutoff.dead_from);
        }
        for span in &mut self.lambda_bodies {
            range(span);
        }
        for anchor in &mut self.crossed_lambdas {
            position(anchor);
        }
        for cleanup in &mut self.cleanup_scopes {
            range(&mut cleanup.span);
            for registration in &mut cleanup.last_in_first_out {
                range(registration);
            }
        }
        for (offset, _) in &mut self.jump_labels {
            position(offset);
        }
        for patterns in &mut self.match_patterns {
            position(&mut patterns.offset);
            for (offset, _) in &mut patterns.slots {
                position(offset);
            }
        }
        for fields in &mut self.pattern_fields {
            position(&mut fields.offset);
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

    pub(crate) fn extend_diagnostics(&mut self, diagnostics: impl IntoIterator<Item = Diagnostic>) {
        self.diagnostics.extend(diagnostics);
    }

    /// Replace the diagnostics with `diagnostics`, computed per file by the database.
    pub(crate) fn set_diagnostics(&mut self, diagnostics: Vec<Diagnostic>) {
        self.diagnostics = diagnostics;
    }

    /// Append what one body added, as returned by `PackageScope::infer_body`.
    pub(crate) fn append_body(&mut self, body: &SemanticModel) {
        let offset = self.declarations.len();
        self.declarations.extend(body.declarations.iter().cloned());
        self.references.extend(body.references.iter().cloned());
        self.attribute_values
            .extend(body.attribute_values.iter().cloned());
        self.diagnostics.extend(body.diagnostics.iter().cloned());
        self.locals.extend(body.locals.iter().map(|local| Local {
            declaration: local.declaration + offset,
            ..local.clone()
        }));
        self.calls.extend(body.calls.iter().cloned());
        self.callable_applications
            .extend(body.callable_applications.iter().cloned());
        self.callable_values
            .extend(body.callable_values.iter().cloned());
        self.block_cutoffs
            .extend(body.block_cutoffs.iter().cloned());
        self.lambda_bodies
            .extend(body.lambda_bodies.iter().cloned());
        self.crossed_lambdas
            .extend(body.crossed_lambdas.iter().copied());
        self.hole_signatures
            .extend(body.hole_signatures.iter().cloned());
        self.effects.extend(body.effects.iter().cloned());
        self.in_place_effects
            .extend(body.in_place_effects.iter().cloned());
        self.function_uses
            .extend(body.function_uses.iter().copied());
        self.requirement_uses
            .extend(body.requirement_uses.iter().copied());
        self.effect_completions
            .extend(body.effect_completions.iter().cloned());
        self.member_methods
            .extend(body.member_methods.iter().cloned());
        self.record_expressions
            .extend(body.record_expressions.iter().cloned());
        self.field_signatures
            .extend(body.field_signatures.iter().cloned());
        self.enum_shorthands
            .extend(body.enum_shorthands.iter().copied());
        self.enum_variants.extend(
            body.enum_variants
                .iter()
                .map(|(key, variants)| (*key, variants.clone())),
        );
        self.cleanup_scopes
            .extend(body.cleanup_scopes.iter().cloned());
        self.jump_labels.extend(body.jump_labels.iter().cloned());
        self.match_patterns
            .extend(body.match_patterns.iter().cloned());
        self.pattern_fields
            .extend(body.pattern_fields.iter().cloned());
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

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Local bindings (`let` / `var` / pattern) that are never read. Names starting with `_` are
    /// ignored.
    pub fn unused_bindings(&self) -> Vec<(Range<usize>, String)> {
        self.locals
            .iter()
            .filter(|local| matches!(local.key, DefKey::Local { .. }))
            .filter(|local| !local.name.as_str().starts_with('_'))
            .filter(|local| {
                !self
                    .references
                    .iter()
                    .any(|reference| reference.target == local.key)
            })
            .filter_map(|local| {
                let span = self.declarations.get(local.declaration)?.span.clone();
                Some((span, local.name.to_string()))
            })
            .collect()
    }

    /// Parameters that are never read. Names starting with `_` are ignored.
    pub fn unused_parameters(&self) -> Vec<(Range<usize>, String)> {
        self.declarations
            .iter()
            .filter(|declaration| declaration.kind == SymbolKind::Parameter)
            .filter(|declaration| {
                let name = declaration.signature.split(':').next().unwrap_or("").trim();
                let name = name.strip_prefix("var ").unwrap_or(name).trim();
                !name.is_empty() && !name.starts_with('_')
            })
            .filter(|declaration| {
                !self
                    .references
                    .iter()
                    .any(|reference| reference.target == declaration.id)
            })
            .map(|declaration| {
                let name = declaration.signature.split(':').next().unwrap_or("").trim();
                let name = name.strip_prefix("var ").unwrap_or(name).trim().to_owned();
                (declaration.span.clone(), name)
            })
            .collect()
    }

    /// Spans of imported callables and attributes that are never used after the import site.
    ///
    /// Only members recorded in [`Self::import_members`] are considered. A member is unused when
    /// that target has at most one reference in this file (the import itself). Operation imports
    /// are omitted for now: call sites resolve to overloads, not the operation identity recorded
    /// at import.
    pub fn unused_import_members(&self) -> Vec<Range<usize>> {
        self.import_members
            .iter()
            .filter(|(_, target)| {
                self.references
                    .iter()
                    .filter(|reference| reference.target == *target)
                    .count()
                    <= 1
            })
            .map(|(span, _)| span.clone())
            .collect()
    }

    pub(crate) fn body_effects(&self) -> &[super::effects::Effect] {
        &self.effects
    }

    /// Resolve the identifier or label at a byte offset.
    pub fn symbol_at(&self, offset: usize) -> Option<Symbol> {
        let (id, kind) = self.occurrence_at(offset)?;
        self.symbol_for(id, kind)
            .map(|symbol| self.with_occurrence_signature(offset, symbol))
    }

    pub(crate) fn call_at(&self, offset: usize) -> Option<&ResolvedCall> {
        self.calls.iter().find(|call| contains(&call.span, offset))
    }

    pub(crate) fn with_occurrence_signature(&self, offset: usize, mut symbol: Symbol) -> Symbol {
        if let Some(call) = self.call_at(offset) {
            symbol.signature = Cow::Owned(call.signature.clone());
        } else if let Some((_, signature)) = self
            .field_signatures
            .iter()
            .find(|(span, _)| contains(span, offset))
        {
            symbol.signature = Cow::Owned(signature.clone());
        }
        symbol
    }

    pub(crate) fn occurrence_at(&self, offset: usize) -> Option<(DefKey, SymbolKind)> {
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

    pub(crate) fn symbol_for(&self, id: DefKey, kind: SymbolKind) -> Option<Symbol> {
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

    /// Prelude type names available in type slots (`Int`, `Never`, `String`, …).
    pub(crate) fn prelude_type_names(&self) -> impl Iterator<Item = &str> {
        self.core.prelude_type_names()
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

    pub(crate) fn trait_occurrences(&self) -> Vec<(Range<usize>, bool)> {
        let mut occurrences: Vec<_> = self
            .declarations
            .iter()
            .filter(|entry| entry.kind == SymbolKind::Trait)
            .map(|entry| (entry.span.clone(), true))
            .chain(
                self.references
                    .iter()
                    .filter(|entry| entry.kind == SymbolKind::Trait)
                    .map(|entry| (entry.span.clone(), false)),
            )
            .collect();
        occurrences.sort_by_key(|(span, declaration)| (span.start, span.end, !declaration));
        occurrences.dedup_by(|(span, _), (previous, _)| span == previous);
        occurrences
    }

    /// Spans that denote the same declaration as the occurrence at `offset`.
    pub fn references_at(&self, offset: usize, include_declaration: bool) -> Vec<Range<usize>> {
        let Some((id, _)) = self.occurrence_at(offset) else {
            return Vec::new();
        };
        self.references_to(id, include_declaration)
    }

    pub(crate) fn reference_names(&self) -> std::collections::HashSet<DefKey> {
        self.declarations
            .iter()
            .map(|declaration| declaration.id)
            .chain(self.references.iter().map(|reference| reference.target))
            .filter(|key| !matches!(key, DefKey::Local { .. }))
            .collect()
    }

    pub(crate) fn references_to(&self, id: DefKey, include_declaration: bool) -> Vec<Range<usize>> {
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
                        Code::of(diagnostic),
                        Some(
                            Code::ImportConflict
                                | Code::DuplicateDeclaration
                                | Code::DuplicateBinding
                                | Code::DuplicateType
                                | Code::DuplicateField
                                | Code::DuplicateTypeParameter
                        )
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
/// Function keys contain the function's name, so renaming a fn (or anything it owns)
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
