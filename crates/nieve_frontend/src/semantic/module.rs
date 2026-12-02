use std::ops::Range;

use crate::{Diagnostic, ParsedSource, parse};

use super::{
    SemanticModel, Symbol, analyze,
    model::{DeclarationId, renamed_source},
};

/// Analysis of files in one module, in the same order as the input sources.
pub struct ModuleAnalysis<'a>(Vec<SemanticModel<'a>>);

pub fn analyze_module<'a>(files: &[(&ParsedSource, &'a str)]) -> ModuleAnalysis<'a> {
    let asts: Vec<_> = files
        .iter()
        .map(|(parsed, text)| parsed.ast(text))
        .collect();
    let inputs: Vec<_> = asts
        .iter()
        .zip(files)
        .map(|(ast, (_, text))| (ast, *text))
        .collect();
    let mut models = analyze(&inputs);
    for ((parsed, _), model) in files.iter().zip(&mut models) {
        let syntax = parsed.syntax_diagnostics();
        if !syntax.is_empty() {
            model.diagnostics = syntax;
        }
    }
    ModuleAnalysis(models)
}

impl<'a> ModuleAnalysis<'a> {
    pub fn diagnostics(&self, file: usize) -> &[Diagnostic] {
        self.0[file].diagnostics()
    }

    pub fn symbol_at(&self, file: usize, offset: usize) -> Option<(usize, Symbol<'a>)> {
        let (id, kind) = self.0[file].occurrence_at(offset)?;
        if matches!(id, DeclarationId::Local(_)) {
            return self.0[file]
                .symbol_for(id, kind)
                .map(|symbol| (file, symbol));
        }
        self.0
            .iter()
            .enumerate()
            .find_map(|(index, model)| model.symbol_for(id, kind).map(|symbol| (index, symbol)))
    }

    pub fn references_at(
        &self,
        file: usize,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<(usize, Range<usize>)> {
        let Some((id, _)) = self.0[file].occurrence_at(offset) else {
            return Vec::new();
        };
        if matches!(id, DeclarationId::Local(_)) {
            return self.0[file]
                .references_to(id, include_declaration)
                .into_iter()
                .map(|span| (file, span))
                .collect();
        }
        self.0
            .iter()
            .enumerate()
            .flat_map(|(index, model)| {
                model
                    .references_to(id, include_declaration)
                    .into_iter()
                    .map(move |span| (index, span))
            })
            .collect()
    }

    /// Collect rename spans and verify that module-wide edits preserve name resolution.
    pub fn rename_spans(
        &self,
        files: &[(&ParsedSource, &str)],
        file: usize,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<(usize, Range<usize>)>> {
        if files.len() == 1 {
            return self.0[file]
                .rename_spans(files[file].1, offset, new_name)
                .map(|spans| spans.into_iter().map(|span| (file, span)).collect());
        }
        let edits = self.references_at(file, offset, true);
        if edits.is_empty() {
            return Some(edits);
        }
        let mut spans = vec![Vec::new(); files.len()];
        for (index, span) in &edits {
            spans[*index].push(span.clone());
        }
        let mut renamed = Vec::new();
        for ((_, text), spans) in files.iter().zip(&spans) {
            if spans.is_empty() {
                renamed.push(None);
            } else {
                let text = renamed_source(text, spans, new_name);
                let parsed = parse(&text).ok()?;
                renamed.push(Some((parsed, text)));
            }
        }
        let inputs: Vec<_> = files
            .iter()
            .zip(&renamed)
            .map(|(&original, changed)| {
                changed
                    .as_ref()
                    .map_or(original, |(parsed, text)| (parsed, text.as_str()))
            })
            .collect();
        let updated = analyze_module(&inputs);
        let preserved = self
            .0
            .iter()
            .zip(&updated.0)
            .zip(&spans)
            .all(|((old, new), spans)| {
                let duplicates = |model: &SemanticModel<'_>| {
                    model
                        .diagnostics()
                        .iter()
                        .filter(|diagnostic| {
                            matches!(
                                diagnostic.code,
                                "nv::semantic::duplicate_declaration"
                                    | "nv::semantic::duplicate_binding"
                            )
                        })
                        .count()
                };
                duplicates(new) <= duplicates(old)
                    && old.same_resolution(new, spans, new_name.len())
            });
        preserved.then_some(edits)
    }
}
