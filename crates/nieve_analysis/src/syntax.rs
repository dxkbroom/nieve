//! Editor features that combine the syntax tree with semantic analysis.

mod argument_label;
mod call;
mod contextual_call;
mod field_construction;
mod import_completion;
mod inlay;
mod signature_help;
mod symbol;

pub use inlay::ParameterTypeHint;
pub use nieve_syntax::*;
pub use signature_help::{CallSignature, CallSignatureHelp};

use std::{borrow::Cow, ops::Range};

use nieve_base::Name;
use tree_sitter::Node;

use crate::semantic::{self, ModuleAnalysis, SemanticModel, Symbol};
use crate::{Diagnostic, FileId};

pub struct CallableDeclaration<'a> {
    pub name: &'a str,
    pub file: FileId,
    pub span: Range<usize>,
    pub signature: Cow<'a, str>,
    pub declaration: Cow<'a, str>,
}

/// Semantic features of a single parsed file, analyzed on its own with the bundled package.
pub trait SourceAnalysis {
    fn parameter_type_hints<'a>(&self, source: &'a str) -> Vec<ParameterTypeHint<'a>>;

    fn call_signature<'a>(&self, source: &'a str, offset: usize) -> Option<CallSignatureHelp<'a>>;

    fn completions<'a>(&self, source: &'a str, offset: usize) -> Vec<Completion<'a>>;

    /// Resolve declarations and references for this source file.
    fn semantic(&self, source: &str) -> SemanticModel;

    /// Report syntax errors, or semantic errors when the syntax is sound.
    fn diagnostics(&self, source: &str) -> Vec<Diagnostic>;

    fn symbol_at(&self, source: &str, offset: usize) -> Option<Symbol>;

    fn references_at(
        &self,
        source: &str,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<std::ops::Range<usize>>;

    fn builtin_type_documentation(
        &self,
        source: &str,
        offset: usize,
    ) -> Option<BuiltinTypeDocumentation>;
}

impl SourceAnalysis for ParsedSource {
    fn parameter_type_hints<'a>(&self, source: &'a str) -> Vec<ParameterTypeHint<'a>> {
        inlay::collect(self.root(), source, &self.semantic(source))
    }

    fn call_signature<'a>(&self, source: &'a str, offset: usize) -> Option<CallSignatureHelp<'a>> {
        signature_help::at(
            self.root(),
            source,
            offset,
            &self.semantic(source),
            &file_callables(self, source),
        )
    }

    fn completions<'a>(&self, source: &'a str, offset: usize) -> Vec<Completion<'a>> {
        let root = self.root();
        if let Some(items) = attribute::complete(root, source, offset, false) {
            return items;
        }
        if let Some(items) = import_completion::at(&[(self, source)], 0, offset, None) {
            return items;
        }
        if let Some(items) = field_construction::complete(root, source, offset) {
            return items;
        }
        symbol::completions(
            root,
            source,
            offset,
            &self.semantic(source),
            &file_callables(self, source),
        )
    }

    /// Resolve declarations and references for this source file.
    fn semantic(&self, source: &str) -> SemanticModel {
        semantic::analyze_files(&[(self, source)]).into_model()
    }

    /// Report syntax errors, or semantic errors when the syntax is sound.
    fn diagnostics(&self, source: &str) -> Vec<Diagnostic> {
        let mut diagnostics = self.syntax_diagnostics();
        if diagnostics.is_empty() {
            diagnostics.extend(self.semantic(source).diagnostics().iter().cloned());
        }
        diagnostics
    }

    fn symbol_at(&self, source: &str, offset: usize) -> Option<Symbol> {
        self.semantic(source).symbol_at(offset)
    }

    fn references_at(
        &self,
        source: &str,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<std::ops::Range<usize>> {
        self.semantic(source)
            .references_at(offset, include_declaration)
    }

    fn builtin_type_documentation(
        &self,
        source: &str,
        offset: usize,
    ) -> Option<BuiltinTypeDocumentation> {
        let root = self.root();
        if offset >= root.end_byte() {
            return None;
        }
        let token = root.descendant_for_byte_range(offset, offset + 1)?;
        let parent = token.parent()?;
        let field = match parent.kind() {
            "type_name" => "name",
            "numeric_literal" => "type",
            _ => return None,
        };
        if token.is_missing() || parent.child_by_field_name(field)? != token {
            return None;
        }
        let span = token.byte_range();
        let name = source.get(span.clone())?;
        let core = semantic::CoreTypes::bundled();
        let info = core.info(name)?;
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
                let (parsed, source) = files
                    .get(owner)
                    .copied()
                    .or_else(|| self.bundled_input(owner))?;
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
        let file = file.index();
        let (parsed, source) = files[file];
        let root = parsed.root();
        let bundled = self
            .package_layout()
            .is_some_and(|(paths, _)| semantic::core::module_at_path(&paths[file]).is_some());
        if let Some(items) = attribute::complete(root, source, offset, bundled) {
            return items;
        }
        if let Some(items) = import_completion::at(files, file, offset, self.package_layout()) {
            return items;
        }
        if let Some(items) = field_construction::complete(root, source, offset) {
            return items;
        }
        let model = self.model(file);
        let functions = module_callables(files, file, self);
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
            let Some((parsed, source)) = files
                .get(owner)
                .copied()
                .or_else(|| self.bundled_input(owner))
            else {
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

    pub fn call_signature(
        &self,
        files: &[(&ParsedSource, &'a str)],
        file: FileId,
        offset: usize,
    ) -> Option<CallSignatureHelp<'a>> {
        let file = file.index();
        let (parsed, source) = files[file];
        let model = self.model(file);
        let functions = module_callables(files, file, self);
        signature_help::at(parsed.root(), source, offset, model, &functions)
    }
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
    analysis: &'tree ModuleAnalysis,
) -> Vec<call::Callable<'tree, 'a>> {
    let model = analysis.model(current);
    let (parsed, source) = files[current];
    let mut functions = file_callables(parsed, source);
    for &(file, start) in &model.visible_callables {
        if file != current {
            let Some((parsed, source)) = files
                .get(file)
                .copied()
                .or_else(|| analysis.bundled_input(file))
            else {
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
