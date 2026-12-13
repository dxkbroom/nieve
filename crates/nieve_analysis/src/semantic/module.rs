use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use crate::{Code, Diagnostic, FileId, ParsedSource};

use super::{
    SemanticModel, Symbol,
    model::{DefKey, InferredThrows, renamed_keys, renamed_source},
};

/// The analysis of one package's inputs, in input order, as the `package_analysis` query
/// builds it.
pub struct ModuleAnalysis {
    pub(crate) models: Vec<std::sync::Arc<SemanticModel>>,
    pub(crate) scope: std::sync::Arc<super::PackageScope>,
    /// The origin of every input.
    pub(crate) origins: Vec<ModuleOrigin>,
    /// Input paths and the current package's source root, which import completion and fixes
    /// read. `None` for detached files.
    paths: Option<(Vec<PathBuf>, PathBuf)>,
}

/// Analyses of edits nobody has made yet, such as a candidate import or rename, used to check
/// that an edit means what it is meant to. Implemented on a private copy of the inputs, so the
/// session is never changed.
pub trait Speculation {
    /// The analysis of the same package with the full text of each listed input replaced.
    fn analysis_with(&mut self, edits: &[(FileId, String)]) -> &ModuleAnalysis;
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
    /// A module of a package the host application provides, such as `world` of `engine`. Every
    /// other input can import it, and its functions may leave out their bodies.
    Host {
        package: std::sync::Arc<str>,
        module: String,
    },
    /// A file outside any package. It sees the bundled package and nothing else by path.
    Detached,
}

/// A file's diagnostics: its syntax errors, and the semantic diagnostics of the recovered tree
/// that do not overlap one, ordered by position. Semantic diagnostics inside a syntax error
/// describe how recovery read the broken text rather than the code, so they are left out.
pub(crate) fn with_syntax_errors(
    syntax: Vec<Diagnostic>,
    semantic: &[Diagnostic],
) -> Vec<Diagnostic> {
    if syntax.is_empty() {
        return semantic.to_vec();
    }
    // An empty span, such as a missing token, still covers the character it points at.
    let covered = |span: &Range<usize>| span.start..span.end.max(span.start + 1);
    let overlaps = |diagnostic: &Diagnostic| {
        let span = covered(&diagnostic.span);
        syntax.iter().any(|error| {
            let error = covered(&error.span);
            span.start < error.end && error.start < span.end
        })
    };
    let mut diagnostics: Vec<_> = semantic
        .iter()
        .filter(|diagnostic| !overlaps(diagnostic))
        .cloned()
        .collect();
    diagnostics.extend(syntax);
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    diagnostics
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
    /// Wrap models computed for a package's inputs, whose diagnostics already include syntax
    /// errors. `paths` are every input's path and the current package's source root, which
    /// import completion and fixes read.
    pub(crate) fn from_models(
        models: Vec<std::sync::Arc<SemanticModel>>,
        origins: Vec<ModuleOrigin>,
        paths: Option<(Vec<PathBuf>, PathBuf)>,
        scope: std::sync::Arc<super::PackageScope>,
    ) -> Self {
        Self {
            models,
            origins,
            paths,
            scope,
        }
    }

    /// The bundled `nv` module input `file` holds, if it is one.
    pub fn bundled_source(&self, file: FileId) -> Option<super::core::BundledSource> {
        match self.origins.get(file.index())? {
            &ModuleOrigin::Bundled(module) => super::core::bundled_source(module),
            _ => None,
        }
    }

    /// Whether input `file` is a module of the bundled `nv` package, either compiled in or
    /// opened from the checkout or cache that holds its sources.
    pub(crate) fn is_bundled(&self, file: usize) -> bool {
        self.bundled_source(FileId::new(file)).is_some()
            || self.package_layout().is_some_and(|(paths, _)| {
                paths
                    .get(file)
                    .is_some_and(|path| super::core::module_at_path(path).is_some())
            })
    }

    pub(crate) fn package_layout(&self) -> Option<(&[PathBuf], &Path)> {
        self.paths
            .as_ref()
            .map(|(paths, root)| (paths.as_slice(), root.as_path()))
    }

    pub(crate) fn model(&self, file: usize) -> &SemanticModel {
        &self.models[file]
    }

    /// The finished semantic model of an analysis input.
    pub fn file_model(&self, file: FileId) -> Option<&SemanticModel> {
        self.models.get(file.index()).map(|model| model.as_ref())
    }

    pub fn diagnostics(&self, file: FileId) -> &[Diagnostic] {
        self.models[file.index()].diagnostics()
    }

    /// Apply in-source `lint::allow` / `warn` / `deny` attributes to `diagnostics`.
    pub fn apply_lint_levels(
        &self,
        diagnostics: Vec<Diagnostic>,
        parsed: &ParsedSource,
        text: &str,
    ) -> Vec<Diagnostic> {
        super::apply_lint_levels(diagnostics, parsed.root(), text, &|name| {
            self.scope.attribute_name_role(name)
        })
    }

    /// Spans of `#[lint::allow]` attributes that silence no diagnostic in `diagnostics`.
    pub fn allows_without_effect(
        &self,
        diagnostics: &[Diagnostic],
        parsed: &ParsedSource,
        text: &str,
    ) -> Vec<std::ops::Range<usize>> {
        super::allows_without_effect(diagnostics, parsed.root(), text, &|name| {
            self.scope.attribute_name_role(name)
        })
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
                    current.with_occurrence_signature(offset, symbol),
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

    /// Collect rename spans and verify, by analyzing the renamed text, that the rename keeps
    /// every reference in every input pointing where it pointed before.
    pub fn rename_spans(
        &self,
        files: &[(&ParsedSource, &str)],
        speculation: &mut dyn Speculation,
        file: FileId,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<(FileId, Range<usize>)>> {
        let edits = self.references_at(file, offset, true);
        if edits.iter().any(|(edit, _)| self.is_bundled(edit.index())) {
            return None;
        }
        if edits.is_empty() {
            return Some(edits);
        }
        let mut spans = vec![Vec::new(); files.len()];
        for (edit, span) in &edits {
            spans[edit.index()].push(span.clone());
        }
        let renamed: Vec<_> = files
            .iter()
            .zip(&spans)
            .enumerate()
            .filter(|(_, (_, spans))| !spans.is_empty())
            .map(|(index, ((_, text), spans))| {
                (FileId::new(index), renamed_source(text, spans, new_name))
            })
            .collect();
        let updated = speculation.analysis_with(&renamed);
        let renamed_keys = renamed_keys(
            self.models
                .iter()
                .zip(&updated.models)
                .map(|(left, right)| (&**left, &**right)),
        );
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

#[derive(Clone, Copy, Default)]
struct Permissions {
    lang_items: bool,
    intrinsics: bool,
}

impl Permissions {
    fn new(requested: &[nieve_syntax::ProjectPermission]) -> Self {
        use nieve_syntax::ProjectPermission::{Intrinsics, LangItems};
        Self {
            lang_items: requested.contains(&LangItems),
            intrinsics: requested.contains(&Intrinsics),
        }
    }
}

pub(super) struct Modules {
    permissions: Vec<Permissions>,
    pub(super) names: Vec<Option<String>>,
    pub(super) packages: Vec<Option<PathBuf>>,
    local_names: Vec<Option<String>>,
    package_names: Vec<Option<String>>,
    dependencies: std::collections::HashMap<PathBuf, std::collections::HashSet<String>>,
    pub(super) aliases: Vec<std::collections::HashMap<String, usize>>,
    core_files: Vec<usize>,
    prelude: Option<usize>,
    host_files: Vec<bool>,
    attributes_by_role: std::collections::HashMap<nieve_base::Name, super::lang::Role>,
    pub(super) scope_schema: super::scope::ScopeSchema,
    pub(super) selections: Vec<super::scope::ScopeSelections>,
    pub(super) loaders: Vec<(usize, crate::ast::Expr)>,
}

impl Modules {
    pub(super) fn new(
        files: &[super::source_text::Input<'_>],
        origins: &[ModuleOrigin],
        core_permissions: &[nieve_syntax::ProjectPermission],
        host_permissions: &std::collections::HashMap<
            std::sync::Arc<str>,
            Vec<nieve_syntax::ProjectPermission>,
        >,
        loaded: Option<&super::scope::LoadedImports>,
    ) -> Self {
        let core_capabilities = Permissions::new(core_permissions);
        let mut permissions = vec![Permissions::default(); files.len()];
        let mut names = vec![None; files.len()];
        let mut packages = vec![None; files.len()];
        let mut local_names = vec![None; files.len()];
        let mut package_names = vec![None; files.len()];
        let mut dependencies = std::collections::HashMap::new();
        let mut core_files = vec![None; super::core::SOURCES.len()];
        let mut host_files = vec![false; files.len()];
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
                    permissions[index] = core_capabilities;
                    let name = super::core::SOURCES[module].0;
                    names[index] = Some(format!("nv::{name}"));
                    local_names[index] = Some(name.to_owned());
                    package_names[index] = Some("nv".to_owned());
                    packages[index] = Some(PathBuf::from("<bundled nv>"));
                    core_files[module] = Some(index);
                }
                ModuleOrigin::Host { package, module } => {
                    names[index] = Some(format!("{package}::{module}"));
                    local_names[index] = Some(module.clone());
                    package_names[index] = Some(package.to_string());
                    packages[index] = Some(PathBuf::from(format!("<host {package}>")));
                    host_files[index] = true;
                    if let Some(requested) = host_permissions.get(package) {
                        permissions[index] = Permissions::new(requested);
                    }
                }
                ModuleOrigin::Detached => {}
            }
        }
        let core_files: Vec<usize> = core_files
            .into_iter()
            .map(|file| file.expect("every bundled nv module is an analysis input"))
            .collect();
        let prelude = core_permissions
            .contains(&nieve_syntax::ProjectPermission::LangItems)
            .then(|| {
                core_files
                    .iter()
                    .copied()
                    .find(|&file| super::lang::is_prelude(files[file].0))
            })
            .flatten();
        let scope_schema = super::scope::ScopeSchema::new(
            core_files
                .iter()
                .copied()
                .filter(|_| core_permissions.contains(&nieve_syntax::ProjectPermission::LangItems))
                .map(|file| {
                    (
                        file,
                        local_names[file].as_deref().expect("bundled module name"),
                        files[file].0,
                    )
                }),
        );
        let mut selections: Vec<_> = files
            .iter()
            .map(|(ast, _)| scope_schema.decode(ast))
            .collect();
        let mut loaders = Vec::new();
        for (file, selections) in selections.iter_mut().enumerate() {
            selections.imports.retain_mut(|import| {
                let Some(expression) = &import.loader else {
                    return true;
                };
                match loaded
                    .and_then(|loaded| loaded.get(&(file, import.module.span.start)))
                    .map(|import| &import.module)
                {
                    Some(Ok(module)) => {
                        import.module.text = nieve_base::Name::new(module);
                        true
                    }
                    Some(Err(diagnostic)) => {
                        selections.diagnostics.push(diagnostic.clone());
                        false
                    }
                    None => {
                        loaders.push((file, expression.clone()));
                        false
                    }
                }
            });
        }
        let mut attributes_by_role = std::collections::HashMap::new();
        if core_permissions.contains(&nieve_syntax::ProjectPermission::LangItems) {
            for &file in &core_files {
                let module = local_names[file].as_deref().expect("bundled module name");
                let prefixes = bundled_prefixes(module);
                for declaration in &files[file].0.attributes {
                    if let Some(role) = super::lang::role_of(&declaration.annotations) {
                        for prefix in &prefixes {
                            let path = format!("{prefix}::{}", declaration.name.text);
                            attributes_by_role.insert(nieve_base::Name::new(&path), role);
                        }
                    }
                }
            }
        }
        let mut modules = Self {
            permissions,
            names,
            packages,
            local_names,
            package_names,
            dependencies,
            aliases: (0..files.len()).map(|_| Default::default()).collect(),
            core_files,
            prelude,
            host_files,
            scope_schema,
            attributes_by_role,
            selections,
            loaders,
        };
        for file in 0..files.len() {
            for import in &modules.selections[file].imports {
                let Some(alias) = import
                    .alias
                    .as_ref()
                    .filter(|alias| alias.text != super::prelude::RESERVED_ROOT)
                else {
                    continue;
                };
                if let Some(target) = modules.resolve(file, import.module.text.as_str()) {
                    modules.aliases[file]
                        .entry(alias.text.to_string())
                        .or_insert(target);
                }
            }
        }
        // Attributes declared in packages can be scope effects too. They are read once the
        // bundled effects have produced each file's imports and aliases.
        let mut scope_schema = std::mem::take(&mut modules.scope_schema);
        let added = scope_schema.add_package_rules(files, &modules);
        modules.scope_schema = scope_schema;
        for (file, added) in added.into_iter().enumerate() {
            for import in &added.imports {
                let Some(alias) = import
                    .alias
                    .as_ref()
                    .filter(|alias| alias.text != super::prelude::RESERVED_ROOT)
                else {
                    continue;
                };
                if let Some(target) = modules.resolve(file, import.module.text.as_str()) {
                    modules.aliases[file]
                        .entry(alias.text.to_string())
                        .or_insert(target);
                }
            }
            let selections = &mut modules.selections[file];
            selections.imports.extend(added.imports);
            selections.exports.extend(added.exports);
            selections.activations.extend(added.activations);
            selections.diagnostics.extend(added.diagnostics);
            selections.consumed.extend(added.consumed);
        }
        for file in 0..files.len() {
            let mut selections = std::mem::take(&mut modules.selections[file]);
            for selection in selections
                .imports
                .iter_mut()
                .chain(&mut selections.exports)
                .chain(&mut selections.activations)
            {
                selection.target = modules.resolve(file, selection.module.text.as_str());
            }
            modules.selections[file] = selections;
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
            || self.host_module(target)
            || self.same_package(from, target)
            || self.packages[from]
                .as_ref()
                .and_then(|root| self.dependencies.get(root))
                .zip(self.package_names[target].as_ref())
                .is_some_and(|(dependencies, package)| dependencies.contains(package))
    }

    /// The `compiler::lang` role of the bundled attribute `name` names, as written.
    pub(super) fn attribute_role(&self, name: &str) -> Option<super::lang::Role> {
        self.attributes_by_role.get(name).copied()
    }

    pub(super) fn has_attribute_role(
        &self,
        annotation: &crate::ast::Annotation,
        role: super::lang::Role,
    ) -> bool {
        self.attributes_by_role
            .get(normalize(annotation.name.text.as_str()).as_str())
            .is_some_and(|declared| *declared == role)
    }

    /// The type path named by the role attribute `role` among `annotations`.
    ///
    /// These arguments configure declarations (a trait's default storage, an operation's
    /// provider), so they are read while declarations are collected, before attribute values are
    /// evaluated. The annotation is found by its declared role, and callers resolve the path in
    /// the declaring module.
    pub(super) fn type_attribute(
        &self,
        annotations: &[crate::ast::Annotation],
        role: super::lang::Role,
    ) -> Option<nieve_base::Name> {
        annotations.iter().find_map(|annotation| {
            if !self.has_attribute_role(annotation, role) {
                return None;
            }
            let crate::ast::AnnotationContent::Arguments(arguments) = &annotation.content else {
                return None;
            };
            let [
                crate::ast::Argument {
                    label: None,
                    value: Some(crate::ast::Expr::Name(name)),
                    ..
                },
            ] = arguments.as_slice()
            else {
                return None;
            };
            Some(nieve_base::Name::new(&normalize(name.text.as_str())))
        })
    }

    pub(super) fn module_spellings(&self, file: usize) -> Vec<&str> {
        let mut paths = Vec::new();
        for (target, path) in self.names.iter().enumerate() {
            let Some(path) = path else {
                continue;
            };
            if self.can_access(file, target) {
                paths.push(path.as_str());
            }
            if self.same_package(file, target)
                && let Some(short) = &self.local_names[target]
            {
                paths.push(short.as_str());
            }
        }
        paths.extend(self.aliases[file].keys().map(String::as_str));
        paths
    }

    pub(super) fn has_permission(
        &self,
        file: usize,
        permission: nieve_syntax::ProjectPermission,
    ) -> bool {
        let Some(permissions) = self.permissions.get(file) else {
            return false;
        };
        match permission {
            nieve_syntax::ProjectPermission::LangItems => permissions.lang_items,
            nieve_syntax::ProjectPermission::Intrinsics => permissions.intrinsics,
        }
    }

    /// Bundled definitions have precedence over role declarations supplied by a host.
    pub(super) fn bundled_first(&self) -> impl Iterator<Item = usize> {
        self.core_files
            .iter()
            .copied()
            .chain((0..self.names.len()).filter(|file| !self.core_files.contains(file)))
    }

    pub(super) fn core_module(&self, file: usize) -> Option<usize> {
        self.core_files.iter().position(|&index| index == file)
    }

    /// The diagnostic for an import of `path` from input `file` that does not resolve.
    ///
    /// Inside a package, or when a loaded host package owns the path's first segment, the
    /// module simply does not exist. A file outside a package can only reach `nv` and host
    /// packages, so its message says that and names the two ways to make the import work.
    pub(super) fn unresolved_import(
        &self,
        file: usize,
        path: &str,
        span: Range<usize>,
    ) -> Diagnostic {
        let (package, module) = path.split_once("::").unwrap_or((path, ""));
        if self.names[file].is_some() || package == "nv" || self.host_package(package) {
            return Code::UnknownModule.diagnostic(format!("unknown module `{path}`"), span);
        }
        let message = if module.is_empty() {
            format!(
                "cannot import `{path}`: this file is not in a package; add a `package.nv` to an \
                 enclosing directory to import the package's modules"
            )
        } else {
            format!(
                "cannot import `{path}`: this file is not in a package and no host package named \
                 `{package}` is loaded; add a `package.nv` to an enclosing directory, or load the \
                 host package that provides `{package}`"
            )
        };
        Code::ImportOutsidePackage.diagnostic(message, span)
    }

    /// Whether a loaded host package is named `name`.
    fn host_package(&self, name: &str) -> bool {
        self.names
            .iter()
            .zip(&self.host_files)
            .any(|(path, &host)| {
                host && path
                    .as_deref()
                    .is_some_and(|path| path.split("::").next() == Some(name))
            })
    }

    /// Whether input `file` is a module of a host package.
    pub(super) fn host_module(&self, file: usize) -> bool {
        self.host_files.get(file).copied().unwrap_or(false)
    }

    pub(super) fn core_file(&self) -> usize {
        self.core_files[0]
    }

    pub(super) fn prelude(&self) -> Option<usize> {
        self.prelude
    }

    pub(super) fn same_package(&self, left: usize, right: usize) -> bool {
        left == right
            || self.packages[left].is_some() && self.packages[left] == self.packages[right]
    }

    /// Inherent impls may live in any module of the type's package. Detached files in one
    /// analysis unit share that identity; they cannot add methods to a packaged type.
    pub(super) fn can_impl(&self, impl_file: usize, type_file: usize) -> bool {
        self.same_package(impl_file, type_file)
            || (self.package_names[impl_file].is_none() && self.package_names[type_file].is_none())
    }
}

pub(crate) fn normalize(path: &str) -> String {
    path.split("::")
        .map(str::trim)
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

#[cfg(test)]
mod syntax_error_tests {
    use super::with_syntax_errors;
    use crate::{Code, Diagnostic};

    fn diagnostic(code: Code, label: &str, span: std::ops::Range<usize>) -> Diagnostic {
        code.diagnostic(label, span)
    }

    #[test]
    fn semantic_diagnostics_overlapping_a_syntax_error_are_left_out() {
        let syntax = vec![
            diagnostic(Code::SyntaxUnexpectedInput, "unexpected", 10..14),
            diagnostic(Code::SyntaxMissingToken, "missing", 30..30),
        ];
        let semantic = [
            diagnostic(Code::UnknownName, "kept before", 0..5),
            diagnostic(Code::UnknownName, "inside", 11..12),
            diagnostic(Code::UnknownName, "straddles", 13..20),
            diagnostic(Code::UnknownName, "kept between", 20..29),
            diagnostic(Code::UnknownName, "at missing token", 30..31),
            diagnostic(Code::UnknownName, "kept after", 31..35),
        ];
        let labels: Vec<_> = with_syntax_errors(syntax, &semantic)
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
        assert_eq!(
            labels,
            [
                "kept before",
                "unexpected",
                "kept between",
                "missing",
                "kept after",
            ]
        );
        assert_eq!(
            with_syntax_errors(Vec::new(), &semantic).len(),
            semantic.len()
        );
    }
}

/// The module paths that reach a bundled module from any package, canonical path first.
///
/// A module under `nv::lang::<ns>` is also written `<ns>` and `nv::<ns>`; another bundled
/// module is also written without the `nv::` root. Every reader of bundled declarations uses this
/// one rule, so resolution and completion agree on the spellings.
pub(super) fn bundled_prefixes(module: &str) -> Vec<String> {
    let mut prefixes = vec![format!("nv::{module}")];
    if let Some(namespace) = module.strip_prefix("lang::") {
        prefixes.push(namespace.to_owned());
        prefixes.push(format!("nv::{namespace}"));
    } else {
        prefixes.push(module.to_owned());
    }
    prefixes
}
