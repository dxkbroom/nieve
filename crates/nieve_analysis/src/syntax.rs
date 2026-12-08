//! Editor features that combine the syntax tree with semantic analysis.

pub(crate) mod annotation_argument;
mod argument_label;
mod call;
mod contextual_call;
mod field_construction;
mod inlay;
mod pattern;
mod signature_help;
mod symbol;

pub use inlay::ParameterTypeHint;
pub use nieve_syntax::*;
pub use signature_help::{CallSignature, CallSignatureHelp};

use std::{borrow::Cow, ops::Range};

use nieve_base::Name;
use tree_sitter::Node;

use crate::FileId;
use crate::semantic::{self, ModuleAnalysis};

pub struct CallableDeclaration<'a> {
    pub name: &'a str,
    pub file: FileId,
    pub span: Range<usize>,
    pub signature: Cow<'a, str>,
    pub declaration: Cow<'a, str>,
}

/// Documentation for the built-in type named at `offset`, from syntax alone.
pub fn builtin_type_documentation(
    parsed: &ParsedSource,
    source: &str,
    offset: usize,
) -> Option<BuiltinTypeDocumentation> {
    builtin_type_documentation_with_core(parsed, source, offset, &semantic::CoreTypes::bundled())
}

pub(crate) fn builtin_type_documentation_with_core(
    parsed: &ParsedSource,
    source: &str,
    offset: usize,
    core: &semantic::CoreTypes,
) -> Option<BuiltinTypeDocumentation> {
    let root = parsed.root();
    if offset >= root.end_byte() {
        return None;
    }
    let member = root.descendant_for_byte_range(offset, offset + 1)?;
    let owner = member.parent()?;
    let token = if owner.kind() == "qualified_name" && member.next_named_sibling().is_none() {
        owner
    } else {
        member
    };
    let parent = token.parent()?;
    let field = match parent.kind() {
        "type_name" => "name",
        "typed_literal" if parent.child_by_field_name("type_arguments").is_none() => {
            let arguments = parent.child_by_field_name("arguments")?;
            let argument = arguments.named_child(0)?;
            if arguments.named_child_count() != 1
                || argument.child_by_field_name("label").is_some()
                || !matches!(
                    argument.child_by_field_name("value")?.kind(),
                    "integer" | "float"
                )
            {
                return None;
            }
            "target"
        }
        _ => return None,
    };
    if token.is_missing() || parent.child_by_field_name(field)? != token {
        return None;
    }
    let span = member.byte_range();
    let name = source.get(span.clone())?;
    let path = crate::semantic::normalize(source.get(token.byte_range())?);
    let info = core.info(&path)?;
    let signature = if info.parameters.is_empty() {
        name.to_owned()
    } else {
        format!(
            "{name}<{}>",
            info.parameters
                .iter()
                .map(Name::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Some(BuiltinTypeDocumentation {
        signature,
        description: info.description.clone(),
        span,
    })
}

impl<'a> ModuleAnalysis {
    pub fn callable_declarations(
        &self,
        files: &[(&ParsedSource, &'a str)],
        file: FileId,
        name: Option<&str>,
    ) -> Vec<CallableDeclaration<'a>> {
        let file = file.index();
        self.model(file)
            .visible_callables
            .iter()
            .filter(|&&(owner, _)| owner == file || name.is_some())
            .filter_map(|&(owner, start)| {
                let (parsed, source) = files.get(owner).copied()?;
                let node = callable_at(parsed, start)?;
                let initializer = node.kind() == "initializer_declaration";
                let named_declaration = if initializer { node.parent()? } else { node };
                let callable_name =
                    source.get(named_declaration.child_by_field_name("name")?.byte_range())?;
                if name.is_some_and(|name| name != callable_name) {
                    return None;
                }
                let body_start = node
                    .child_by_field_name("body")
                    .map_or(node.end_byte(), |body| body.start_byte());
                let header = source.get(node.start_byte()..body_start)?.trim_end();
                let original = source.get(node.byte_range())?;
                let mut signature = Cow::Borrowed(header);
                let mut declaration = Cow::Borrowed(original);
                if let Some(hint) = self
                    .inferred_throws(FileId::new(owner))
                    .iter()
                    .find(|hint| hint.offset == body_start)
                    && let Some(anchor) = node.child_by_field_name(if initializer {
                        "parameters"
                    } else {
                        "return_type"
                    })
                    && !anchor.is_missing()
                    && anchor.end_byte() <= node.start_byte() + header.len()
                {
                    let insertion = anchor.end_byte() - node.start_byte();
                    let clause = format!(" {}", hint.label);
                    signature.to_mut().insert_str(insertion, &clause);
                    declaration.to_mut().insert_str(insertion, &clause);
                }
                Some(CallableDeclaration {
                    name: callable_name,
                    file: FileId::new(owner),
                    span: node.byte_range(),
                    signature,
                    declaration,
                })
            })
            .collect()
    }

    pub fn parameter_type_hints(
        &self,
        parsed: &ParsedSource,
        source: &'a str,
        file: FileId,
    ) -> Vec<ParameterTypeHint<'a>> {
        inlay::collect(parsed.root(), source, self.model(file.index()))
    }

    pub fn completions(
        &self,
        files: &[(&ParsedSource, &'a str)],
        file: FileId,
        offset: usize,
    ) -> Vec<Completion<'a>> {
        let (parsed, source) = files[file.index()];
        if let Some(items) =
            annotation_argument::complete(parsed.root(), source, offset, file.index(), None, || {
                (self.model(file.index()), self.scope.as_ref())
            })
        {
            return items;
        }
        file_completions(
            files,
            file.index(),
            offset,
            self.is_bundled(file.index()),
            || self.model(file.index()),
            || self.model(file.index()),
        )
    }

    pub fn call_signature(
        &self,
        files: &[(&ParsedSource, &'a str)],
        file: FileId,
        offset: usize,
    ) -> Option<CallSignatureHelp<'a>> {
        file_call_signature(files, file.index(), offset, self.model(file.index()))
    }
}

fn attribute_completions<'a>(
    model: &semantic::SemanticModel,
    prefix: &str,
    range: std::ops::Range<usize>,
    source: &'a str,
    bundled: bool,
    target: Option<semantic::AttributeTarget>,
) -> Vec<Completion<'a>> {
    let mut items = Vec::new();
    if model
        .visible_attributes
        .iter()
        .any(|entry| entry.documentation && target.is_none_or(|target| entry.allows(target)))
        && let Some(signature) = model.documentation_signature()
    {
        let snippet = signature.snippet();
        items.extend(
            signature
                .names(!prefix.is_empty())
                .filter(|name| name.starts_with(prefix))
                .map(|name| {
                    let mut item = attribute::call_completion(
                        name.to_owned(),
                        signature.signature(name),
                        &snippet,
                        source,
                        range.clone(),
                    );
                    item.kind = SymbolKind::Attribute;
                    item
                }),
        );
    }
    items.extend(
        model
            .visible_attributes
            .iter()
            .filter(|entry| {
                (!entry.trusted_only || bundled)
                    && !entry.documentation
                    && entry.name.starts_with(prefix)
                    && (!prefix.is_empty()
                        || (!entry.name.starts_with("nv::") && !entry.name.starts_with("lang::")))
                    && target.is_none_or(|target| entry.allows(target))
            })
            .map(|entry| {
                let mut item = attribute::call_completion(
                    entry.name.clone(),
                    entry.signature.clone(),
                    &entry.arguments,
                    source,
                    range.clone(),
                );
                item.kind = SymbolKind::Attribute;
                item
            }),
    );
    items
}

pub(crate) fn manifest_completions<'a, 'm>(
    parsed: &ParsedSource,
    source: &'a str,
    offset: usize,
    model: impl FnOnce() -> &'m semantic::SemanticModel,
) -> Vec<Completion<'a>> {
    let Some((_, range, prefix)) = attribute::name_edit(parsed.root(), source, offset, "#![")
    else {
        return Vec::new();
    };
    attribute_completions(
        model(),
        prefix,
        range,
        source,
        false,
        Some(semantic::AttributeTarget::Package),
    )
}

pub(crate) fn file_completions<'a, 'm>(
    files: &[(&ParsedSource, &'a str)],
    file: usize,
    offset: usize,
    bundled: bool,
    scope_model: impl Fn() -> &'m semantic::SemanticModel,
    model: impl FnOnce() -> &'m semantic::SemanticModel,
) -> Vec<Completion<'a>> {
    let (parsed, source) = files[file];
    let root = parsed.root();
    if let Some(items) = attribute::complete(root, source, offset, |prefix, range, node| {
        attribute_completions(
            scope_model(),
            prefix,
            range,
            source,
            bundled,
            node.and_then(semantic::AttributeTarget::from_syntax),
        )
    }) {
        return items;
    }
    if let Some((_, range, prefix)) = attribute::name_edit(root, source, offset, "#![") {
        return attribute_completions(
            scope_model(),
            prefix,
            range,
            source,
            bundled,
            Some(semantic::AttributeTarget::Module),
        );
    }
    if let Some(items) = field_construction::complete(root, source, offset) {
        return items;
    }
    let model = model();
    if let Some(items) = symbol::exclusive_completions(root, source, offset, model) {
        return items;
    }
    if let Some(items) = pattern::completions(root, source, offset, model) {
        return items;
    }
    let functions = module_callables(files, file, model);
    let mut items = symbol::completions(root, source, offset, model, &functions);
    let Some(before) = source.get(..offset) else {
        return items;
    };
    if offset
        .checked_sub(1)
        .and_then(|start| root.descendant_for_byte_range(start, offset))
        .is_some_and(|node| node.kind() == "comment")
    {
        return items;
    }
    let prefix = before
        .rsplit(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .next()
        .unwrap_or_default();
    if before[..before.len() - prefix.len()]
        .trim_end()
        .ends_with('.')
    {
        return items;
    }
    for &(owner, start) in &model.visible_structs {
        if owner == file {
            continue;
        }
        let Some((parsed, source)) = files.get(owner).copied() else {
            continue;
        };
        if let Some(record) = parsed
            .root()
            .named_descendant_for_byte_range(start, start + 1)
            .and_then(|name| name.parent())
            .filter(|node| node.kind() == "struct_declaration")
            && let Some(item) = symbol::struct_candidate(record, prefix, source)
            && !items.iter().any(|other| other.name == item.name)
        {
            items.push(item);
        }
    }
    items
}

pub(crate) fn file_call_signature<'a>(
    files: &[(&ParsedSource, &'a str)],
    file: usize,
    offset: usize,
    model: &semantic::SemanticModel,
) -> Option<CallSignatureHelp<'a>> {
    let (parsed, source) = files[file];
    let functions = module_callables(files, file, model);
    signature_help::at(parsed.root(), source, offset, model, &functions)
}

fn file_callables<'tree, 'a>(
    parsed: &'tree ParsedSource,
    source: &'a str,
) -> Vec<call::Callable<'tree, 'a>> {
    call::functions(parsed.root())
        .into_iter()
        .map(|node| call::Callable { node, source })
        .collect()
}

fn module_callables<'tree, 'a>(
    files: &[(&'tree ParsedSource, &'a str)],
    current: usize,
    model: &semantic::SemanticModel,
) -> Vec<call::Callable<'tree, 'a>> {
    let (parsed, source) = files[current];
    let mut functions = file_callables(parsed, source);
    for &(file, start) in &model.visible_callables {
        if file != current {
            let Some((parsed, source)) = files.get(file).copied() else {
                continue;
            };
            if let Some(node) = callable_at(parsed, start)
                && matches!(node.kind(), "function_declaration" | "operation_function")
            {
                functions.push(call::Callable { node, source });
            }
        }
    }
    functions
}

fn callable_at(parsed: &ParsedSource, start: usize) -> Option<Node<'_>> {
    parsed
        .root()
        .descendant_for_byte_range(start, start + 1)?
        .parent()
        .filter(|node| {
            matches!(
                node.kind(),
                "function_declaration" | "initializer_declaration" | "operation_function"
            )
        })
}
