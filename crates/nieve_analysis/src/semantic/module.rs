use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::{Diagnostic, FileId, ParsedSource, parse};

use super::{
    SemanticModel, Symbol, analyze,
    model::{DefKey, InferredThrows, renamed_keys, renamed_source},
};

/// Analysis of file modules, in the same order as the input sources.
pub struct ModuleAnalysis {
    core: super::core::CoreLibrary,
    models: Vec<SemanticModel>,
    layout: Option<PackageLayout>,
    /// The origin of every input when the caller supplied them, as package graphs do.
    origins: Vec<ModuleOrigin>,
    /// Input paths and the current package's source root, for an analysis built from origins.
    paths: Option<(Vec<PathBuf>, PathBuf)>,
    source_count: usize,
    appended_core: Vec<usize>,
}

#[derive(Clone)]
pub(crate) struct PackageLayout {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) source_root: PathBuf,
    /// `package.nv` text keyed by package root, for every package that owns an input path.
    pub(crate) manifests: PackageManifests,
}

/// The package an analysis input belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageOrigin {
    /// The package root directory.
    pub root: PathBuf,
    /// The name the manifest declares.
    pub name: String,
    /// The names of the packages it declares as dependencies.
    pub dependencies: Vec<String>,
}

/// Where one analysis input comes from, which fixes its module path and what it can import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleOrigin {
    /// A module of a user package, named by its path below `src/` or `test/`, such as
    /// `network::client`.
    Package {
        package: std::sync::Arc<PackageOrigin>,
        module: String,
    },
    /// A module of the bundled `nv` package, by its position in the bundled sources.
    Bundled(usize),
    /// A file outside any package. It sees the bundled package and nothing else by path.
    Detached,
}

/// Package manifest text keyed by package root directory.
///
/// Analysis reads manifests only from this map, never from disk, so unsaved manifests and
/// in-memory packages analyze the same way as files on disk.
pub type PackageManifests = BTreeMap<PathBuf, String>;

pub fn analyze_files(files: &[(&ParsedSource, &str)]) -> ModuleAnalysis {
    analyze_sources(files, None)
}

/// Analyze package sources, reading the `package.nv` manifests that own `paths` from disk.
pub fn analyze_package(
    files: &[(&ParsedSource, &str)],
    paths: Vec<PathBuf>,
    source_root: &Path,
) -> ModuleAnalysis {
    let manifests = crate::package::read_manifests(&paths, source_root);
    analyze_package_with_manifests(files, paths, source_root, manifests)
}

/// Analyze package sources with caller-supplied manifests and no filesystem access.
pub fn analyze_package_with_manifests(
    files: &[(&ParsedSource, &str)],
    paths: Vec<PathBuf>,
    source_root: &Path,
    manifests: PackageManifests,
) -> ModuleAnalysis {
    assert_eq!(files.len(), paths.len());
    analyze_sources(
        files,
        Some(PackageLayout {
            paths,
            source_root: source_root.to_owned(),
            manifests,
        }),
    )
}

fn analyze_sources(
    files: &[(&ParsedSource, &str)],
    layout: Option<PackageLayout>,
) -> ModuleAnalysis {
    let asts: Vec<_> = files
        .iter()
        .map(|(parsed, text)| parsed.ast(text))
        .collect();
    let mut inputs: Vec<_> = asts
        .iter()
        .zip(files)
        .map(|(ast, (_, text))| (ast, super::SourceText::Plain(text)))
        .collect();
    let core = super::core::CoreLibrary::parse();
    let core_asts = core.asts();
    let mut core_files = vec![None; super::core::SOURCES.len()];
    if let Some(layout) = &layout {
        for (file, path) in layout.paths.iter().enumerate() {
            if let Some(module) = super::core::module_at_path(path) {
                core_files[module] = Some(file);
            }
        }
    }
    let mut appended_core = Vec::new();
    let core_files: Vec<_> = core_files
        .into_iter()
        .enumerate()
        .map(|(module, file)| {
            file.unwrap_or_else(|| {
                let index = inputs.len();
                let (_, source) = super::core::SOURCES[module];
                inputs.push((&core_asts[module], super::SourceText::Plain(source)));
                appended_core.push(module);
                index
            })
        })
        .collect();
    let origins = layout_origins(layout.as_ref(), inputs.len(), &core_files);
    let mut models = analyze(
        &inputs,
        &origins,
        &std::sync::Arc::new(super::CoreTypes::new(&core_asts)),
    );
    debug_assert!(
        core_files.iter().any(|&file| file < files.len())
            || models
                .iter()
                .skip(files.len())
                .all(|model| model.diagnostics.is_empty()),
        "invalid bundled nv: {:?}",
        models
            .iter()
            .skip(files.len())
            .map(|model| &model.diagnostics)
            .collect::<Vec<_>>()
    );
    for ((parsed, _), model) in files.iter().zip(&mut models) {
        let syntax = parsed.syntax_diagnostics();
        if !syntax.is_empty() {
            model.diagnostics = syntax;
        }
    }
    ModuleAnalysis {
        core,
        models,
        layout,
        origins: Vec::new(),
        paths: None,
        source_count: files.len(),
        appended_core,
    }
}

/// Analyze inputs whose package and module are already known, such as the files a package graph
/// selects. Every bundled module must be among the inputs; nothing is appended.
pub(crate) fn analyze_modules(
    files: &[(&ParsedSource, &str)],
    origins: &[ModuleOrigin],
) -> ModuleAnalysis {
    assert_eq!(files.len(), origins.len());
    let asts: Vec<_> = files
        .iter()
        .map(|(parsed, text)| parsed.ast(text))
        .collect();
    let inputs: Vec<_> = asts
        .iter()
        .zip(files)
        .map(|(ast, (_, text))| (ast, super::SourceText::Plain(text)))
        .collect();
    let core = super::core::CoreLibrary::parse();
    let mut models = analyze(
        &inputs,
        origins,
        &std::sync::Arc::new(super::CoreTypes::new(&core.asts())),
    );
    for ((parsed, _), model) in files.iter().zip(&mut models) {
        let syntax = parsed.syntax_diagnostics();
        if !syntax.is_empty() {
            model.diagnostics = syntax;
        }
    }
    ModuleAnalysis {
        core,
        models,
        layout: None,
        origins: origins.to_vec(),
        paths: None,
        source_count: files.len(),
        appended_core: Vec::new(),
    }
}

/// Derive each input's origin from file paths and manifests, for callers that only know a
/// package layout. Package-graph callers supply origins directly.
fn layout_origins(
    layout: Option<&PackageLayout>,
    count: usize,
    core_files: &[usize],
) -> Vec<ModuleOrigin> {
    let mut origins = vec![ModuleOrigin::Detached; count];
    if let Some(layout) = layout {
        let current_root = layout.source_root.parent().unwrap_or(&layout.source_root);
        let mut packages = BTreeMap::new();
        for (index, path) in layout.paths.iter().enumerate() {
            let root = path
                .ancestors()
                .skip(1)
                .find(|path| layout.manifests.contains_key(*path))
                .unwrap_or(current_root);
            let package = packages
                .entry(root.to_owned())
                .or_insert_with(|| {
                    let manifest = layout.manifests.get(root).map_or("", String::as_str);
                    std::sync::Arc::new(PackageOrigin {
                        root: root.to_owned(),
                        name: crate::package::name_from_manifest(root, manifest),
                        dependencies: crate::package::workspace_dependencies(manifest),
                    })
                })
                .clone();
            let relative = path
                .strip_prefix(root.join("src"))
                .or_else(|_| path.strip_prefix(root.join("test")))
                .or_else(|_| path.strip_prefix(&layout.source_root))
                .unwrap_or(path);
            origins[index] = ModuleOrigin::Package {
                package,
                module: module_path(relative),
            };
        }
    }
    for (module, &file) in core_files.iter().enumerate() {
        origins[file] = ModuleOrigin::Bundled(module);
    }
    origins
}

/// The module path of a file relative to its source root: `network/client.nv` is
/// `network::client`.
pub(crate) fn module_path(relative: &Path) -> String {
    relative
        .with_extension("")
        .iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join("::")
}

impl ModuleAnalysis {
    /// Wrap models computed for a package's inputs, none appended. Syntax errors replace a
    /// file's semantic diagnostics, as in [`analyze_modules`]. `paths` are every input's path and
    /// the current package's source root, which import completion and fixes read.
    pub(crate) fn from_models(
        files: &[&ParsedSource],
        mut models: Vec<SemanticModel>,
        origins: Vec<ModuleOrigin>,
        paths: Option<(Vec<PathBuf>, PathBuf)>,
    ) -> Self {
        for (parsed, model) in files.iter().zip(&mut models) {
            let syntax = parsed.syntax_diagnostics();
            if !syntax.is_empty() {
                model.diagnostics = syntax;
            }
        }
        Self {
            core: super::core::CoreLibrary::parse(),
            models,
            layout: None,
            origins,
            paths,
            source_count: files.len(),
            appended_core: Vec::new(),
        }
    }

    /// Every file's model rendered as text, for comparing two analyzers.
    #[doc(hidden)]
    pub fn fingerprint(&self) -> Vec<String> {
        self.models.iter().map(SemanticModel::fingerprint).collect()
    }

    pub(crate) fn into_model(mut self) -> SemanticModel {
        self.models.remove(0)
    }

    /// The bundled `nv` module that analysis appended after the inputs, if `file` is one.
    pub fn bundled_source(&self, file: FileId) -> Option<super::core::BundledSource> {
        if let Some(&ModuleOrigin::Bundled(module)) = self.origins.get(file.index()) {
            return super::core::bundled_source(module);
        }
        super::core::bundled_source(
            *self
                .appended_core
                .get(file.index().checked_sub(self.source_count)?)?,
        )
    }

    /// Whether input `file` is a module of the bundled `nv` package.
    pub(crate) fn is_bundled(&self, file: usize) -> bool {
        self.bundled_source(FileId::new(file)).is_some()
            || self.layout.as_ref().is_some_and(|layout| {
                layout
                    .paths
                    .get(file)
                    .is_some_and(|path| super::core::module_at_path(path).is_some())
            })
    }

    pub(crate) fn bundled_input(&self, index: usize) -> Option<(&ParsedSource, &'static str)> {
        let module = *self
            .appended_core
            .get(index.checked_sub(self.source_count)?)?;
        self.core.input(module)
    }

    pub(crate) fn package_layout(&self) -> Option<(&[PathBuf], &Path)> {
        if let Some((paths, root)) = &self.paths {
            return Some((paths.as_slice(), root.as_path()));
        }
        self.layout
            .as_ref()
            .map(|layout| (layout.paths.as_slice(), layout.source_root.as_path()))
    }

    /// Re-analyze edited inputs under this analysis' package layout and manifests, or its
    /// origins.
    pub(crate) fn reanalyze(&self, files: &[(&ParsedSource, &str)]) -> ModuleAnalysis {
        if self.origins.is_empty() {
            return analyze_sources(files, self.layout.clone());
        }
        let mut analysis = analyze_modules(files, &self.origins);
        analysis.paths.clone_from(&self.paths);
        analysis
    }
    pub(crate) fn model(&self, file: usize) -> &SemanticModel {
        &self.models[file]
    }
    pub fn diagnostics(&self, file: FileId) -> &[Diagnostic] {
        self.models[file.index()].diagnostics()
    }

    pub fn call_fixes(&self, file: FileId, range: Range<usize>) -> Vec<super::model::CallFix> {
        let model = &self.models[file.index()];
        model
            .call_fixes
            .iter()
            .filter(|fix| {
                range.start <= fix.diagnostic.span.end && fix.diagnostic.span.start <= range.end
            })
            .filter(|fix| model.diagnostics.contains(&fix.diagnostic))
            .cloned()
            .collect()
    }

    /// Inferred types and their insertion offsets after unannotated `let` names.
    pub fn binding_type_hints(&self, file: FileId) -> impl Iterator<Item = (usize, String)> + '_ {
        let model = &self.models[file.index()];
        model.locals.iter().filter_map(|local| {
            let ty = local.ty.as_ref().filter(|_| local.show_type_hint)?;
            let offset = model.declarations[local.declaration].span.end;
            Some((offset, ty.to_string()))
        })
    }

    pub fn inferred_throws(&self, file: FileId) -> &[InferredThrows] {
        &self.models[file.index()].inferred_throws
    }

    pub fn symbol_at(&self, file: FileId, offset: usize) -> Option<(FileId, Symbol)> {
        let current = &self.models[file.index()];
        let (id, kind) = current.occurrence_at(offset)?;
        if matches!(id, DefKey::Local { .. }) {
            return current.symbol_for(id, kind).map(|symbol| (file, symbol));
        }
        self.models.iter().enumerate().find_map(|(index, model)| {
            model.symbol_for(id, kind).map(|symbol| {
                (
                    FileId::new(index),
                    current.with_call_signature(offset, symbol),
                )
            })
        })
    }

    pub fn references_at(
        &self,
        file: FileId,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<(FileId, Range<usize>)> {
        let Some((id, _)) = self.models[file.index()].occurrence_at(offset) else {
            return Vec::new();
        };
        if matches!(id, DefKey::Local { .. }) {
            return self.models[file.index()]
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
                    .map(move |span| (FileId::new(index), span))
            })
            .collect()
    }

    /// Collect rename spans and verify that edits across modules preserve name resolution.
    pub fn rename_spans(
        &self,
        files: &[(&ParsedSource, &str)],
        file: FileId,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<(FileId, Range<usize>)>> {
        if files.len() == 1
            && self.package_layout().is_none()
            && self
                .symbol_at(file, offset)
                .is_none_or(|(definition, _)| definition == file)
        {
            return self.models[file.index()]
                .rename_spans(files[file.index()].1, offset, new_name)
                .map(|spans| spans.into_iter().map(|span| (file, span)).collect());
        }
        let edits = self.references_at(file, offset, true);
        if edits
            .iter()
            .any(|(edit, _)| edit.index() >= self.source_count || self.is_bundled(edit.index()))
        {
            return None;
        }
        if edits.is_empty() {
            return Some(edits);
        }
        let mut spans = vec![Vec::new(); files.len()];
        for (edit, span) in &edits {
            spans[edit.index()].push(span.clone());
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
        let updated = self.reanalyze(&inputs);
        let renamed_keys = renamed_keys(self.models.iter().zip(&updated.models));
        let preserved =
            self.models
                .iter()
                .zip(&updated.models)
                .zip(&spans)
                .all(|((old, new), spans)| {
                    old.same_resolution(new, spans, new_name.len(), &renamed_keys)
                });
        preserved.then_some(edits)
    }
}

pub(super) struct Modules {
    pub(super) names: Vec<Option<String>>,
    pub(super) packages: Vec<Option<PathBuf>>,
    local_names: Vec<Option<String>>,
    package_names: Vec<Option<String>>,
    dependencies: std::collections::HashMap<PathBuf, std::collections::HashSet<String>>,
    pub(super) aliases: Vec<std::collections::HashMap<String, usize>>,
    core_files: Vec<usize>,
}

impl Modules {
    pub(super) fn new(files: &[super::source_text::Input<'_>], origins: &[ModuleOrigin]) -> Self {
        let mut names = vec![None; files.len()];
        let mut packages = vec![None; files.len()];
        let mut local_names = vec![None; files.len()];
        let mut package_names = vec![None; files.len()];
        let mut dependencies = std::collections::HashMap::new();
        let mut core_files = vec![None; super::core::SOURCES.len()];
        for (index, origin) in origins.iter().enumerate() {
            match origin {
                ModuleOrigin::Package { package, module } => {
                    dependencies
                        .entry(package.root.clone())
                        .or_insert_with(|| package.dependencies.iter().cloned().collect());
                    names[index] = Some(format!("{}::{module}", package.name));
                    packages[index] = Some(package.root.clone());
                    local_names[index] = Some(module.clone());
                    package_names[index] = Some(package.name.clone());
                }
                &ModuleOrigin::Bundled(module) => {
                    let name = super::core::SOURCES[module].0;
                    names[index] = Some(format!("nv::{name}"));
                    local_names[index] = Some(name.to_owned());
                    package_names[index] = Some("nv".to_owned());
                    packages[index] = Some(PathBuf::from("<bundled nv>"));
                    core_files[module] = Some(index);
                }
                ModuleOrigin::Detached => {}
            }
        }
        let core_files: Vec<usize> = core_files
            .into_iter()
            .map(|file| file.expect("every bundled nv module is an analysis input"))
            .collect();
        let mut modules = Self {
            names,
            packages,
            local_names,
            package_names,
            dependencies,
            aliases: (0..files.len()).map(|_| Default::default()).collect(),
            core_files,
        };
        for (file, (ast, _)) in files.iter().enumerate() {
            for import in &ast.imports {
                let Some(alias) = import
                    .alias
                    .as_ref()
                    .filter(|alias| alias.text != super::prelude::RESERVED_ROOT)
                else {
                    continue;
                };
                if let Some(target) = modules.resolve(file, &path_name(&import.path)) {
                    modules.aliases[file]
                        .entry(alias.text.to_string())
                        .or_insert(target);
                }
            }
        }
        modules
    }

    pub(super) fn resolve(&self, file: usize, name: &str) -> Option<usize> {
        if name == "self" {
            return Some(file);
        }
        if let Some(&target) = self.aliases[file].get(name) {
            return Some(target);
        }
        let requested = normalize(name);
        if requested.starts_with("nv::") {
            return self
                .core_files
                .iter()
                .copied()
                .find(|&index| self.names[index].as_deref() == Some(requested.as_str()));
        }
        if let Some(index) = self.names.iter().enumerate().position(|(index, path)| {
            path.as_deref() == Some(requested.as_str()) && self.can_access(file, index)
        }) {
            return Some(index);
        }
        self.local_names
            .iter()
            .enumerate()
            .position(|(index, path)| {
                self.same_package(file, index) && path.as_deref() == Some(requested.as_str())
            })
    }

    pub(super) fn can_access(&self, from: usize, target: usize) -> bool {
        self.core_module(target).is_some()
            || self.same_package(from, target)
            || self.packages[from]
                .as_ref()
                .and_then(|root| self.dependencies.get(root))
                .zip(self.package_names[target].as_ref())
                .is_some_and(|(dependencies, package)| dependencies.contains(package))
    }

    pub(super) fn core_module(&self, file: usize) -> Option<usize> {
        self.core_files.iter().position(|&index| index == file)
    }

    pub(super) fn core_file(&self) -> usize {
        self.core_files[0]
    }

    pub(super) fn same_package(&self, left: usize, right: usize) -> bool {
        left == right
            || self.packages[left].is_some() && self.packages[left] == self.packages[right]
    }
}

pub(super) fn normalize(path: &str) -> String {
    path.split("::")
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("::")
}

pub(super) fn path_name(path: &[crate::ast::Text]) -> String {
    path.iter()
        .map(|part| part.text)
        .collect::<Vec<_>>()
        .join("::")
}

#[cfg(test)]
mod thread_tests {
    #[test]
    fn analysis_crosses_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<super::ModuleAnalysis>();
    }
}
