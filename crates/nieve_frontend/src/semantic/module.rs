use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use crate::{Diagnostic, ParsedSource, parse};

use super::{
    SemanticModel, Symbol, analyze,
    model::{DeclarationId, InferredThrows, renamed_source},
};

/// Analysis of file modules, in the same order as the input sources.
pub struct ModuleAnalysis<'a> {
    models: Vec<SemanticModel<'a>>,
    layout: Option<PackageLayout>,
}

#[derive(Clone)]
pub(crate) struct PackageLayout {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) source_root: PathBuf,
}

pub fn analyze_files<'a>(files: &[(&ParsedSource, &'a str)]) -> ModuleAnalysis<'a> {
    analyze_sources(files, None)
}

pub fn analyze_package<'a>(
    files: &[(&ParsedSource, &'a str)],
    paths: Vec<PathBuf>,
    source_root: &Path,
) -> ModuleAnalysis<'a> {
    assert_eq!(files.len(), paths.len());
    analyze_sources(
        files,
        Some(PackageLayout {
            paths,
            source_root: source_root.to_owned(),
        }),
    )
}

fn analyze_sources<'a>(
    files: &[(&ParsedSource, &'a str)],
    layout: Option<PackageLayout>,
) -> ModuleAnalysis<'a> {
    let asts: Vec<_> = files
        .iter()
        .map(|(parsed, text)| parsed.ast(text))
        .collect();
    let inputs: Vec<_> = asts
        .iter()
        .zip(files)
        .map(|(ast, (_, text))| (ast, *text))
        .collect();
    let mut models = analyze(&inputs, layout.as_ref());
    for ((parsed, _), model) in files.iter().zip(&mut models) {
        let syntax = parsed.syntax_diagnostics();
        if !syntax.is_empty() {
            model.diagnostics = syntax;
        }
    }
    ModuleAnalysis { models, layout }
}

impl<'a> ModuleAnalysis<'a> {
    pub(crate) fn package_layout(&self) -> Option<(&[PathBuf], &Path)> {
        self.layout
            .as_ref()
            .map(|layout| (layout.paths.as_slice(), layout.source_root.as_path()))
    }
    pub(crate) fn model(&self, file: usize) -> &SemanticModel<'a> {
        &self.models[file]
    }
    pub fn diagnostics(&self, file: usize) -> &[Diagnostic] {
        self.models[file].diagnostics()
    }

    pub fn collection_fixes(
        &self,
        file: usize,
        range: Range<usize>,
    ) -> Vec<super::model::CollectionFix> {
        let model = &self.models[file];
        model
            .collection_fixes
            .iter()
            .filter(|fix| {
                range.start <= fix.diagnostic.span.end && fix.diagnostic.span.start <= range.end
            })
            .filter(|fix| model.diagnostics.contains(&fix.diagnostic))
            .cloned()
            .collect()
    }

    /// Inferred types and their insertion offsets after unannotated `let` names.
    pub fn binding_type_hints(&self, file: usize) -> impl Iterator<Item = (usize, String)> + '_ {
        let model = &self.models[file];
        model.locals.iter().filter_map(|local| {
            let ty = local.ty.as_ref().filter(|_| local.show_type_hint)?;
            let offset = model.declarations[local.declaration].span.end;
            Some((offset, ty.to_string()))
        })
    }

    pub fn inferred_throws(&self, file: usize) -> &[InferredThrows] {
        &self.models[file].inferred_throws
    }

    pub fn intrinsic_hover_at(
        &self,
        file: usize,
        offset: usize,
    ) -> Option<&super::builtins::IntrinsicHover> {
        self.models[file]
            .intrinsic_hovers
            .iter()
            .find(|(span, _)| span.contains(&offset))
            .map(|(_, hover)| hover)
    }

    pub fn symbol_at(&self, file: usize, offset: usize) -> Option<(usize, Symbol<'a>)> {
        let (id, kind) = self.models[file].occurrence_at(offset)?;
        if matches!(id, DeclarationId::Local(_)) {
            return self.models[file]
                .symbol_for(id, kind)
                .map(|symbol| (file, symbol));
        }
        self.models.iter().enumerate().find_map(|(index, model)| {
            model
                .symbol_for(id, kind)
                .map(|symbol| (index, self.models[file].with_call_signature(offset, symbol)))
        })
    }

    pub fn references_at(
        &self,
        file: usize,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<(usize, Range<usize>)> {
        let Some((id, _)) = self.models[file].occurrence_at(offset) else {
            return Vec::new();
        };
        if matches!(id, DeclarationId::Local(_)) {
            return self.models[file]
                .references_to(id, include_declaration)
                .into_iter()
                .map(|span| (file, span))
                .collect();
        }
        self.models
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

    /// Collect rename spans and verify that edits across modules preserve name resolution.
    pub fn rename_spans(
        &self,
        files: &[(&ParsedSource, &str)],
        file: usize,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<(usize, Range<usize>)>> {
        if files.len() == 1 && self.layout.is_none() {
            return self.models[file]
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
        let updated = analyze_sources(&inputs, self.layout.clone());
        let preserved = self
            .models
            .iter()
            .zip(&updated.models)
            .zip(&spans)
            .all(|((old, new), spans)| old.same_resolution(new, spans, new_name.len()));
        preserved.then_some(edits)
    }
}
