//! The salsa database: inputs and the first tracked queries.
//!
//! The session parses source text itself (with tree-sitter, so an edit can reuse the previous
//! tree) and stores the parse next to the text as one input. Queries start from that parse.
//! Nothing here reads the disk.

mod attributes;
mod bodies;
mod diagnostics;
mod effects;
mod evaluation;
mod graph;
mod hir;
mod host;
mod host_api;
mod ide;
mod items;
mod lookup;
mod reflection;
mod resolver;
mod signatures;

pub use crate::eval::text_intrinsics::{
    TextIntrinsicError, TextIntrinsicValue, apply_text_intrinsic, is_text_intrinsic,
};
pub use bodies::{function_body, function_run_source};
pub use diagnostics::{
    FileDiagnostics, file_diagnostics, file_diagnostics_before_lints, package_diagnostics,
};
pub use graph::{
    Dependency, Manifest, PackageGraph, PackageInputs, ProjectDiagnostic, package_graph,
    package_inputs, package_manifest, workspace_packages,
};
pub use hir::{function_chunk_symbol, function_hir, linked_function_hir};
pub use host::{
    HostOp, declared_ops, function_host_calls, missing_ops, module_host_calls, required_ops,
};
pub use host_api::{
    AssertionReport, Host, RunError, RunLimits, RunValue, runtime_debug, runtime_equality_failure,
};
pub(crate) use ide::builtin_type_documentation_at;
pub use ide::{
    builtin_type_documentation, call_signature, completions, manifest_completions, references_at,
    symbol_at,
};
pub use items::{ItemId, ItemTree, item_ast, item_tree};
pub use lookup::{items_named, methods_named, operation_overloads};
pub use nieve_syntax::ProjectPermission;
pub use signatures::{
    CallableKey, CallableKind, EnumData, EnumId, EnumKey, FieldData, FunctionId, FunctionSignature,
    ModuleId, ModuleScope, ParameterSignature, StructData, StructId, StructKey, VariantData,
    VariantPayload, constant_type, enum_data, function_signature, module_scope, package_enums,
    package_functions, package_modules, package_structs, struct_data,
};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use nieve_base::VfsPath;
use salsa::{Durability, Setter};

use crate::{Code, ModuleAnalysis, ParsedSource, ast, parse};
use crate::{ast::MapPositions as _, semantic::SourceText};
/// The query surface of Nieve analysis.
#[salsa::db]
pub trait Db: salsa::Database {}

/// One source file: its path, its text, and the parse of that text.
#[salsa::input(debug)]
pub struct SourceFile {
    #[returns(ref)]
    pub path: VfsPath,
    #[returns(ref)]
    pub text: Arc<str>,
    #[returns(ref)]
    pub parse: Parse,
    #[returns(ref)]
    items: Vec<items::ItemLocation>,
}

/// A parse stored as an input. Two parses compare equal only when they are the same tree, so a
/// new parse always counts as a change.
#[derive(Clone)]
pub struct Parse(Arc<ParsedSource>);

impl Parse {
    pub fn new(parsed: ParsedSource) -> Self {
        Self(Arc::new(parsed))
    }

    pub fn source(&self) -> &ParsedSource {
        &self.0
    }
}

impl PartialEq for Parse {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Parse {}

impl std::fmt::Debug for Parse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Parse(..)")
    }
}

impl SourceFile {
    /// Create a file input, parsing `text`.
    pub fn parsed(db: &dyn Db, path: VfsPath, text: Arc<str>, durability: Durability) -> Self {
        let parse = parse_text(&text);
        Self::from_parse(db, path, text, parse, durability)
    }

    fn from_parse(
        db: &dyn Db,
        path: VfsPath,
        text: Arc<str>,
        parse: Parse,
        durability: Durability,
    ) -> Self {
        let items = items::new_items(db, &parse, &text, durability);
        SourceFile::builder(path, text, parse, items)
            .durability(durability)
            .new(db)
    }

    /// Replace the text and its parse, keeping the file's durability.
    pub fn set_parsed_text(self, db: &mut dyn Db, text: Arc<str>) {
        self.set_parse_and_text(db, parse_text(&text), text, None);
    }

    fn set_parse_and_text(
        self,
        db: &mut dyn Db,
        parse: Parse,
        text: Arc<str>,
        edited_function: Option<usize>,
    ) {
        if !edited_function
            .is_some_and(|start| items::update_function_item(db, self, &parse, &text, start))
        {
            let items = items::update_items(db, self, &parse, &text);
            if self.items(db) != &items {
                self.set_items(db).to(items);
            }
        }
        self.set_text(db).to(text);
        self.set_parse(db).to(parse);
    }
}

impl SourceFile {
    /// Replace `range` of the text with `replacement`, reparsing incrementally from the current
    /// tree. Returns `false`, changing nothing, if `range` is not a byte range of the text on
    /// character boundaries.
    pub fn edit_text(
        self,
        db: &mut dyn Db,
        range: std::ops::Range<usize>,
        replacement: &str,
    ) -> bool {
        let old = self.text(db).clone();
        if range.start > range.end
            || !old.is_char_boundary(range.start)
            || !old.is_char_boundary(range.end)
        {
            return false;
        }
        let mut text = String::with_capacity(old.len() - range.len() + replacement.len());
        text.push_str(&old[..range.start]);
        text.push_str(replacement);
        text.push_str(&old[range.end..]);
        let (parse, edited_function) = self
            .parse(db)
            .source()
            .reparse_with_function(&old, range, replacement, &text)
            .expect("the Nieve grammar loads");
        self.set_parse_and_text(db, Parse::new(parse), text.into(), edited_function);
        true
    }
}

fn parse_text(text: &str) -> Parse {
    Parse::new(parse(text).expect("the Nieve grammar loads"))
}

/// What a package is, which decides how its files are analyzed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackageKind {
    /// The bundled `nv` package. Every other package depends on it implicitly.
    Bundled,
    /// A package with a `package.nv` manifest.
    User,
    /// An on-disk copy of the bundled `nv` sources: the checkout that built this binary, or the
    /// read-only copy an editor opens from the language server's cache. It is analyzed as the
    /// bundled package itself, with its files standing in for the compiled-in modules, so it has
    /// the bundled package's permissions and is not subject to the reserved-name rule. The
    /// session decides which packages are copies; nothing else can obtain this kind.
    BundledCopy,
    /// Files outside any package. They see the bundled package and each other's declarations,
    /// but have no module paths.
    Detached,
}

/// A package: its root, its manifest and its own source files. Dependencies come from
/// [`package_graph`], not from this input.
#[salsa::input(debug)]
pub struct PackageData {
    /// The canonical package root, or the directory of detached files.
    #[returns(ref)]
    pub root: VfsPath,
    #[returns(copy)]
    pub kind: PackageKind,
    /// The `package.nv` file, read as an ordinary source file so unsaved edits apply.
    #[returns(copy)]
    pub manifest: Option<SourceFile>,
    /// The package's files under `src/` and `test/`, sorted by path.
    #[returns(ref)]
    pub files: Vec<SourceFile>,
    /// An explicitly configured host environment for this analysis unit.
    /// None inherits the embedding session's host API.
    #[default]
    #[returns(ref)]
    pub hosts: Option<Vec<HostPackage>>,
}

/// A workspace: a grouping of packages under a directory with a `workspace.nv` file. Packages
/// resolve `source: workspace()` dependencies among the members of their workspaces.
#[salsa::input(debug)]
pub struct WorkspaceData {
    #[returns(ref)]
    pub root: VfsPath,
    #[returns(copy)]
    pub manifest: Option<SourceFile>,
    #[returns(ref)]
    pub members: Vec<PackageData>,
}

/// Settings shared by the whole session: the bundled package and every loaded package and
/// workspace.
#[salsa::input(singleton, debug)]
pub struct SessionConfig {
    #[returns(copy)]
    pub core: PackageData,
    #[returns(ref)]
    pub packages: Vec<PackageData>,
    #[returns(ref)]
    pub workspaces: Vec<WorkspaceData>,
    #[returns(ref)]
    pub resources: HashMap<String, Arc<str>>,
}

/// A package a host application provides under a name it chooses. Its modules are ordinary
/// `.nv` files whose functions may leave out their bodies: the host implements them.
#[salsa::input(debug)]
pub struct HostPackage {
    /// The name scripts import it by, such as `engine` in `engine::world`.
    #[returns(ref)]
    pub name: String,
    /// Each module's path below the package, such as `world` or `world::entities`, and its file.
    #[returns(ref)]
    pub modules: Vec<(String, SourceFile)>,
}

/// The host packages every user package and detached file can import without declaring a
/// dependency. The bundled `nv` package does not see them.
#[salsa::input(singleton, debug)]
pub struct HostApi {
    #[returns(ref)]
    pub packages: Vec<HostPackage>,
}

impl HostApi {
    pub fn for_package(db: &dyn Db, package: PackageData) -> &[HostPackage] {
        package
            .hosts(db)
            .as_deref()
            .unwrap_or_else(|| Self::get(db).packages(db))
    }
}

/// Assemble the file view expected by clients that need a single AST in absolute coordinates.
#[salsa::tracked(returns(ref))]
pub fn ast_file(db: &dyn Db, file: SourceFile) -> ast::SourceFile {
    let mut ast = ast::SourceFile::default();
    for &items::ItemLocation { id, start } in file.items(db) {
        if let Some(item) = item_ast(db, id) {
            let mut item = (**item).clone();
            item.map_positions(&mut |position| position + start);
            ast.push_item(item);
        }
    }
    ast
}

/// The index of the bundled types, built from the session's high-durability compiled-in `nv`
/// files. Those files are already parsed in [`load_core`], so this reuses their trees instead of
/// parsing the bundled sources a second time. The core package text is durable and unchanged by
/// ordinary edits, so the index still runs once per database rather than on every package scope.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn core_types(db: &dyn Db) -> Arc<crate::semantic::CoreTypes> {
    let core = SessionConfig::get(db).core(db);
    let asts: Vec<_> = core
        .files(db)
        .iter()
        .map(|&file| file.parse(db).source().ast(file.text(db)))
        .collect();
    Arc::new(crate::semantic::CoreTypes::new(&asts))
}

/// The package-level part of analysis: modules, declarations, signatures, imports, operations,
/// constants and parameter defaults, computed from the item trees of the package's inputs.
///
/// Item trees leave bodies out, so editing inside a body does not re-run this query.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn package_scope(db: &dyn Db, package: PackageData) -> ScopedPackage {
    let has_loader = package_inputs(db, package).files.iter().any(|&file| {
        item_tree(db, file).ast.inner_annotations.iter().any(|attribute| {
            matches!(&attribute.annotation.content, crate::ast::AnnotationContent::Arguments(arguments)
                if arguments.first().is_some_and(|arg| matches!(arg.value, Some(crate::ast::Expr::Call { .. }))))
        })
    });
    if !has_loader {
        return assemble_package_scope(db, package, None);
    }
    let bootstrap = bootstrap_scope(db, package);
    let loaded = bootstrap
        .scope
        .loader_imports()
        .iter()
        .map(|(file, expression)| {
            let span = crate::semantic::expression_span(expression);
            let (program, call) =
                bootstrap
                    .scope
                    .compile_loader_call(core_types(db), *file, expression);
            let module = program
                .and_then(|program| {
                    evaluation::evaluate_loader(db, package, program)
                        .map_err(crate::semantic::evaluation_diagnostic)
                })
                .and_then(|value| match value {
                    crate::eval::Value::CodeObject(module) => Ok(module),
                    _ => Err(Code::LoaderImport
                        .diagnostic("a loader must return a CodeObject", span.clone())),
                });
            (
                (*file, span.start),
                crate::semantic::LoadedImport { module, call },
            )
        })
        .collect();
    assemble_package_scope(db, package, Some(&loaded))
}

/// The early scope includes ordinary imports but excludes every loader-backed import.
#[salsa::tracked(returns(ref), no_eq)]
fn bootstrap_scope(db: &dyn Db, package: PackageData) -> ScopedPackage {
    assemble_package_scope(db, package, None)
}

fn assemble_package_scope(
    db: &dyn Db,
    package: PackageData,
    imports: Option<&crate::semantic::LoadedImports>,
) -> ScopedPackage {
    let inputs = package_inputs(db, package);
    let trees: Vec<_> = inputs
        .files
        .iter()
        .map(|&file| item_tree(db, file))
        .collect();
    let files: Vec<_> = trees
        .iter()
        .map(|tree| (&tree.ast, SourceText(&tree.text)))
        .collect();
    let core = core_types(db).clone();
    let (scope, models) = crate::semantic::analyze_scope(
        &files,
        &inputs.origins,
        &inputs.core_permissions,
        &inputs.host_permissions,
        &core,
        imports,
    );
    let modules = module_paths(db, package).clone();
    let keys = scope.keys(modules);
    ScopedPackage {
        scope: Arc::new(scope),
        models,
        keys,
    }
}

/// Module identity follows the package inputs even when declaration analysis has changed.
#[salsa::tracked(returns(ref))]
fn module_paths(db: &dyn Db, package: PackageData) -> Vec<String> {
    let inputs = package_inputs(db, package);
    inputs
        .files
        .iter()
        .zip(&inputs.origins)
        .map(|(file, origin)| match origin {
            crate::ModuleOrigin::Package { package, module } => {
                format!("{}::{module}", package.name)
            }
            &crate::ModuleOrigin::Bundled(module) => {
                format!("nv::{}", nieve_core_lib::SOURCES[module].0)
            }
            crate::ModuleOrigin::Host { package, module } => format!("{package}::{module}"),
            crate::ModuleOrigin::Detached => file.path(db).as_path().display().to_string(),
        })
        .collect()
}

/// The result of [`package_scope`]: the scope bodies resolve against, and each file's model
/// before bodies.
pub(crate) struct ScopedPackage {
    pub(crate) scope: Arc<crate::semantic::PackageScope>,
    pub(crate) models: Vec<crate::semantic::SemanticModel>,
    /// Stable keys of the scope's callables and structs.
    pub(crate) keys: crate::semantic::ScopeKeys,
}

/// One file's finished model: its part of the package scope with the bodies it declares
/// appended, labelled with what callables throw, in absolute positions and with its final
/// diagnostics. `None` if `package` does not read `file`.
///
/// A body edit re-runs this query only for that file and for files whose models point into it,
/// not for the rest of the package.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn file_model(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Option<Arc<crate::semantic::SemanticModel>> {
    let inputs = package_inputs(db, package);
    let index = inputs.files.iter().position(|&input| input == file)?;
    let ScopedPackage { scope, models, .. } = package_scope(db, package);
    let mut model = models[index].clone();
    model.append_body(file_attribute_model(db, package, file, index));
    for &function in diagnostics::file_functions(db, package, file) {
        if let Some(body) = bodies::body_projected_model(db, function) {
            model.append_body(body);
        }
    }
    let escaping = |callee| {
        effects::function_for_body(db, package, callee)
            .map(|function| effects::function_effects(db, function).clone())
            .unwrap_or_default()
    };
    scope.label_effects(index, &mut model, &escaping);
    scope.label_contracts(index, &mut model);
    model.read_documentation(|key| {
        models[index]
            .evaluated_documentation(attributes::attributes_of(db, package, key))
            .map(str::to_owned)
    });
    model.map_positions(index, &|owner, position| {
        items::item_span_map(db, inputs.files[owner]).absolute(position)
    });
    model.set_diagnostics(
        file_diagnostics(db, package, file)
            .clone()
            .unwrap_or_default(),
    );
    Some(Arc::new(model))
}

/// Attribute bodies and typed literal arguments can resolve against the already indexed
/// declarations. Run them outside package scope, where their bodies can be queried independently.
#[salsa::tracked(returns(ref), no_eq)]
fn file_attribute_model(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    index: usize,
) -> crate::semantic::SemanticModel {
    let scoped = package_scope(db, package);
    let tree = item_tree(db, file);
    let evaluate = |expression| evaluation::evaluate_in_package(db, package, expression);
    let mut model = crate::semantic::empty_model(core_types(db));
    for &owner in &attributes::attachments(db, package, file, index).order {
        if let Some(values) =
            attributes::declaration_attributes(db, package, file, index, owner, None)
        {
            model.append_body(values);
        }
    }
    let mut ordinals = std::collections::HashMap::new();
    for attribute in &tree.ast.attributes {
        let name = attribute.name.text;
        let ordinal = ordinals.entry(name).or_insert(0);
        let key = crate::semantic::ItemKey::attribute(index, name, *ordinal);
        *ordinal += 1;
        if attribute.body.is_none()
            && !attribute
                .parameters
                .iter()
                .any(|param| param.default.is_some())
        {
            continue;
        }
        let Some(body) = evaluation::attribute_body(db, package, key) else {
            continue;
        };
        let Some(start) = tree
            .attribute_item(name, key.ordinal)
            .and_then(|item| items::item_start(db, file, item))
        else {
            continue;
        };
        let mut body_model = body.model.clone();
        if !body.model.deferred_attributes.is_empty()
            && let Some(annotations) =
                scoped
                    .scope
                    .check_attribute_body_annotations(key, &body.model, &evaluate)
        {
            body_model.append_body(&annotations);
        }
        let spans = items::item_span_map(db, file);
        body_model.map_positions(index, &|_, position| spans.relative(start + position));
        model.append_body(&body_model);
    }
    model
}

/// Interface occurrences in the requesting file, with declaration flags.
pub fn trait_occurrences(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Vec<(std::ops::Range<usize>, bool)> {
    let Some(model) = file_model(db, package, file) else {
        return Vec::new();
    };
    model.trait_occurrences()
}

/// Whole-package analysis: every file's [`file_model`]. Positions are absolute.
///
/// The result is not compared across revisions; any change to an input recomputes it, but the
/// models are shared, so only the files an edit touches are rebuilt.
#[salsa::tracked(returns(ref), no_eq)]
pub fn package_analysis(db: &dyn Db, package: PackageData) -> ModuleAnalysis {
    let inputs = package_inputs(db, package);
    let models = inputs
        .files
        .iter()
        .map(|&file| file_model(db, package, file).clone().unwrap())
        .collect();
    ModuleAnalysis::from_models(
        models,
        inputs.origins.clone(),
        analysis_paths(db, package),
        Arc::clone(&package_scope(db, package).scope),
    )
}

/// Input paths and the source root of a user package, which import completion and fixes read.
fn analysis_paths(
    db: &dyn Db,
    package: PackageData,
) -> Option<(Vec<std::path::PathBuf>, std::path::PathBuf)> {
    (package.kind(db) == PackageKind::User).then(|| {
        let paths = package_inputs(db, package)
            .files
            .iter()
            .map(|file| file.path(db).as_path().to_owned())
            .collect();
        (paths, package.root(db).as_path().join("src"))
    })
}

/// A private copy of a session's inputs for analyzing edits nobody has made: candidate import
/// fixes and renames are checked by analyzing the edited text here, so the session never
/// changes and readers on other threads are never cancelled.
///
/// Nothing is copied until the first [`Speculation`](crate::Speculation) call, so a request
/// that finds nothing to check costs nothing. Then the fork copies input handles, not analysis
/// (text and parses are shared) and analyzes the package once; later calls re-run only the
/// queries an edit affects, as in the session.
pub struct Fork<'a> {
    source: &'a dyn Db,
    package: PackageData,
    scratch: Option<Scratch>,
}

impl<'a> Fork<'a> {
    /// A fork of `package` as `db` sees it.
    pub fn new(db: &'a dyn Db, package: PackageData) -> Self {
        Self {
            source: db,
            package,
            scratch: None,
        }
    }
}

struct Scratch {
    db: Database,
    package: PackageData,
    /// Every input of the package, in the order of the original package's inputs.
    inputs: Vec<SourceFile>,
    /// The original text of each input, to restore inputs that a later call does not edit.
    texts: Vec<(Arc<str>, Parse)>,
    edited: Vec<usize>,
}

impl Scratch {
    /// Copy the inputs that `package` sees from `db`.
    fn new(db: &dyn Db, package: PackageData) -> Self {
        let mut scratch = Database::default();
        let config = load_core(&mut scratch);
        let original = SessionConfig::get(db);
        let original_core = original.core(db);
        let copied_core = config.core(&scratch);
        let files: HashMap<_, _> = original_core
            .files(db)
            .iter()
            .copied()
            .zip(copied_core.files(&scratch).iter().copied())
            .chain(
                original_core
                    .manifest(db)
                    .zip(copied_core.manifest(&scratch)),
            )
            .collect();
        for (&source, &destination) in &files {
            let text = source.text(db);
            if text != destination.text(&scratch) {
                destination.set_parse_and_text(
                    &mut scratch,
                    source.parse(db).clone(),
                    text.clone(),
                    None,
                );
            }
        }
        let mut copier = Copier {
            db,
            files,
            packages: HashMap::from([(original_core, copied_core)]),
        };
        let packages: Vec<_> = original
            .packages(db)
            .iter()
            .map(|&package| copier.package(&scratch, package))
            .collect();
        let workspaces: Vec<_> = original
            .workspaces(db)
            .iter()
            .map(|&workspace| {
                let manifest = workspace
                    .manifest(db)
                    .map(|file| copier.file(&scratch, file));
                let members = workspace
                    .members(db)
                    .iter()
                    .map(|&member| copier.package(&scratch, member))
                    .collect();
                WorkspaceData::new(&scratch, workspace.root(db).clone(), manifest, members)
            })
            .collect();
        let target = copier.package(&scratch, package);
        let hosts: Vec<_> = HostApi::get(db)
            .packages(db)
            .iter()
            .map(|&host| {
                let modules = host
                    .modules(db)
                    .iter()
                    .map(|(module, file)| (module.clone(), copier.file(&scratch, *file)))
                    .collect();
                HostPackage::new(&scratch, host.name(db).clone(), modules)
            })
            .collect();
        let inputs: Vec<_> = package_inputs(db, package)
            .files
            .iter()
            .map(|&file| copier.file(&scratch, file))
            .collect();
        config.set_packages(&mut scratch).to(packages);
        config.set_workspaces(&mut scratch).to(workspaces);
        config
            .set_resources(&mut scratch)
            .to(original.resources(db).clone());
        HostApi::get(&scratch).set_packages(&mut scratch).to(hosts);
        debug_assert_eq!(inputs, package_inputs(&scratch, target).files);
        let texts = inputs
            .iter()
            .map(|file| (file.text(&scratch).clone(), file.parse(&scratch).clone()))
            .collect();
        Self {
            db: scratch,
            package: target,
            inputs,
            texts,
            edited: Vec::new(),
        }
    }
}

/// Copies input handles from one database into another, once each.
struct Copier<'a> {
    db: &'a dyn Db,
    files: HashMap<SourceFile, SourceFile>,
    packages: HashMap<PackageData, PackageData>,
}

impl Copier<'_> {
    fn file(&mut self, scratch: &Database, file: SourceFile) -> SourceFile {
        let db = self.db;
        *self.files.entry(file).or_insert_with(|| {
            SourceFile::from_parse(
                scratch,
                file.path(db).clone(),
                file.text(db).clone(),
                file.parse(db).clone(),
                Durability::LOW,
            )
        })
    }

    fn package(&mut self, scratch: &Database, package: PackageData) -> PackageData {
        if let Some(&copied) = self.packages.get(&package) {
            return copied;
        }
        let db = self.db;
        let manifest = package.manifest(db).map(|file| self.file(scratch, file));
        let files = package
            .files(db)
            .iter()
            .map(|&file| self.file(scratch, file))
            .collect();
        let hosts = package.hosts(db).as_ref().map(|hosts| {
            hosts
                .iter()
                .map(|&host| {
                    let modules = host
                        .modules(db)
                        .iter()
                        .map(|(module, file)| (module.clone(), self.file(scratch, *file)))
                        .collect();
                    HostPackage::new(scratch, host.name(db).clone(), modules)
                })
                .collect()
        });
        let copied =
            PackageData::builder(package.root(db).clone(), package.kind(db), manifest, files)
                .hosts(hosts)
                .new(scratch);
        self.packages.insert(package, copied);
        copied
    }
}

impl crate::Speculation for Fork<'_> {
    fn analysis_with(&mut self, edits: &[(crate::FileId, String)]) -> &ModuleAnalysis {
        let (source, package) = (self.source, self.package);
        self.scratch
            .get_or_insert_with(|| Scratch::new(source, package))
            .analysis_with(edits)
    }
}

impl Scratch {
    fn analysis_with(&mut self, edits: &[(crate::FileId, String)]) -> &ModuleAnalysis {
        for index in std::mem::take(&mut self.edited) {
            if !edits.iter().any(|(file, _)| file.index() == index) {
                let (text, parse) = self.texts[index].clone();
                self.inputs[index].set_parse_and_text(&mut self.db, parse, text, None);
            }
        }
        for (file, text) in edits {
            self.inputs[file.index()].set_parsed_text(&mut self.db, text.as_str().into());
            self.edited.push(file.index());
        }
        package_analysis(&self.db, self.package)
    }
}

/// Add the bundled `nv` package as high-durability inputs and record it in the session config.
pub fn load_core(db: &mut dyn Db) -> SessionConfig {
    let files: Vec<_> = nieve_core_lib::SOURCES
        .iter()
        .zip(nieve_core_lib::RELATIVE_PATHS)
        .map(|(&(_, text), relative)| {
            SourceFile::parsed(
                db,
                VfsPath::in_memory(format!("<bundled nv>/{relative}")),
                text.into(),
                Durability::HIGH,
            )
        })
        .collect();
    let manifest = SourceFile::parsed(
        db,
        VfsPath::in_memory("<bundled nv>/package.nv"),
        nieve_core_lib::MANIFEST.into(),
        Durability::HIGH,
    );
    let core = PackageData::builder(
        VfsPath::in_memory("<bundled nv>"),
        PackageKind::Bundled,
        Some(manifest),
        files,
    )
    .durability(Durability::HIGH)
    .new(db);
    let _host = HostApi::builder(Vec::new())
        .durability(Durability::HIGH)
        .new(db);
    SessionConfig::builder(core, Vec::new(), Vec::new(), HashMap::new())
        .durability(Durability::HIGH)
        .new(db)
}

/// A database that owns its storage. Clone it to hand a read-only handle to another thread.
#[salsa::db]
#[derive(Clone, Default)]
pub struct Database {
    storage: salsa::Storage<Self>,
}

impl Database {
    /// A database that reports every salsa event to `log`, for tests and tracing.
    pub fn with_event_log(log: Arc<Mutex<Vec<salsa::Event>>>) -> Self {
        Self {
            storage: salsa::Storage::new(Some(Box::new(move |event| {
                log.lock().expect("event log lock").push(event);
            }))),
        }
    }
}

#[salsa::db]
impl salsa::Database for Database {}

#[salsa::db]
impl Db for Database {}

/// Warm `package_scope` only; used by assembly latency probes.
#[cfg(feature = "assembly_probe")]
pub fn probe_package_scope(db: &dyn Db, package: PackageData) {
    let _ = package_scope(db, package);
}

/// Full file model assembly, including a second `file_diagnostics` pass; used by assembly probes.
#[cfg(feature = "assembly_probe")]
pub fn probe_file_model(db: &dyn Db, package: PackageData, file: SourceFile) {
    let _ = file_model(db, package, file);
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use indoc::indoc;
    use std::sync::{Arc, Mutex};

    use nieve_base::VfsPath;
    use salsa::plumbing::AsId;
    use salsa::{Database as _, Durability, EventKind, Id};

    use super::{Database, SourceFile, ast_file, item_ast, load_core};

    type Log = Arc<Mutex<Vec<salsa::Event>>>;

    /// The queries that executed since the last call, as (query name, input id).
    fn executed(db: &Database, log: &Log) -> Vec<(String, Id)> {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some((
                    db.ingredient_debug_name(database_key.ingredient_index())
                        .into_owned(),
                    database_key.key_index(),
                )),
                _ => None,
            })
            .collect()
    }

    fn file(db: &Database, name: &str, text: &str) -> SourceFile {
        SourceFile::parsed(
            db,
            VfsPath::in_memory(format!("/workspace/{name}")),
            text.into(),
            Durability::LOW,
        )
    }

    #[test]
    fn reflected_shapes_specialize_fields_and_backdate_unrelated_types() {
        use super::{PackageData, PackageKind, attributes, file_model};
        use crate::eval::Value;
        use salsa::Setter;
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let config = load_core(&mut db);
        let text = include_str!("../../../examples/semantics/valid/reflect_shapes.nv");
        let input = file(&db, "reflection.nv", text);
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/workspace"),
            PackageKind::Detached,
            None,
            vec![input],
        );
        config.set_packages(&mut db).to(vec![package]);
        let offset = text.find("describe").unwrap();
        let fetch = |db: &Database, offset| {
            let model = file_model(db, package, input).as_ref().unwrap();
            assert!(model.diagnostics().is_empty(), "{:?}", model.diagnostics());
            let (owner, _) = model.occurrence_at(offset).unwrap();
            attributes::attributes_of(db, package, owner).clone()
        };
        let before = fetch(&db, offset);
        let [fields, variants] = before.as_ref() else {
            panic!("expected both reflections")
        };
        let Value::List(fields) = &fields.value else {
            panic!("expected fields")
        };
        assert!(matches!(fields.as_slice(), [Value::Record { fields, .. }]
            if matches!(&fields[1].1, Value::String(ty) if ty == "String")
                && matches!(&fields[3].1, Value::FieldRef { owner: crate::semantic::Type::Struct(owner), index: 0, .. }
                    if owner.arguments.len() == 1)));
        let Value::List(variants) = &variants.value else {
            panic!("expected variants")
        };
        assert_eq!(variants.len(), 3);
        let Value::Record { fields, .. } = &variants[2] else {
            panic!("expected a variant")
        };
        let Value::List(payload) = &fields[1].1 else {
            panic!("expected a payload")
        };
        assert!(matches!(payload.as_slice(), [Value::Record { fields, .. }]
            if matches!(&fields[1].1, Value::String(ty) if ty == "String")));
        executed(&db, &log);

        let member = text.find("value: T").unwrap() + "value: ".len();
        assert!(input.edit_text(&mut db, member..member + 1, "Bool"));
        let after = fetch(&db, offset + 3);
        assert_ne!(before[0].value, after[0].value);
        assert_eq!(before[1].value, after[1].value);
        assert_eq!(
            executed(&db, &log)
                .iter()
                .filter(|(name, _)| name == "reflect")
                .count(),
            1
        );
    }

    #[test]
    fn attribute_bodies_run_with_constants_and_defaults_and_recheck_after_edits() {
        use crate::eval::{Expression, Kind, Value};
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let config = load_core(&mut db);
        let text = indoc! {r#"
            pub const BASE = 40;
            attribute score(_ base: Int, bonus value: Int = add(base, 2)) -> Int {
                value
            }
            #[score(BASE)]
            function checked() -> Unit {}
            function unrelated() -> Int { 0 }
        "#};
        let input = file(&db, "score.nv", text);
        let package = super::PackageData::new(
            &db,
            VfsPath::in_memory("/workspace"),
            super::PackageKind::Detached,
            None,
            vec![input],
        );
        use salsa::Setter as _;
        config.set_packages(&mut db).to(vec![package]);
        let name = nieve_base::Name::new("score");
        let attribute = crate::semantic::ItemKey::attribute(0, name, 0);
        let value = super::evaluation::evaluate_in_package(
            &db,
            package,
            Expression {
                span: 0..0,
                kind: Kind::Attribute(
                    attribute,
                    vec![
                        Some(Value::Integer {
                            negative: false,
                            magnitude: 40,
                        }),
                        None,
                    ],
                ),
            },
        );
        assert_eq!(
            value,
            Ok(Value::Integer {
                negative: false,
                magnitude: 42
            })
        );
        assert!(
            super::file_diagnostics(&db, package, input)
                .as_ref()
                .unwrap()
                .is_empty()
        );
        executed(&db, &log);

        let text = text.replace(
            "function unrelated() -> Int { 0 }",
            "function unrelated() -> Int { 1 }",
        );
        input.set_parsed_text(&mut db, text.clone().into());
        assert!(
            super::file_diagnostics(&db, package, input)
                .as_ref()
                .unwrap()
                .is_empty()
        );
        assert!(
            !executed(&db, &log)
                .iter()
                .any(|(query, _)| query == "attribute_body")
        );

        let edited = text.replace("    value", "    divide(value, 0)");
        input.set_parsed_text(&mut db, edited.clone().into());
        let diagnostics = super::file_diagnostics(&db, package, input)
            .as_ref()
            .unwrap();
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("{diagnostics:?}")
        };
        assert_eq!(diagnostic.code, Code::EvalArithmetic);
        assert_eq!(&edited[diagnostic.span.clone()], "score");
        assert!(
            executed(&db, &log)
                .iter()
                .any(|(query, _)| query == "attribute_body")
        );
    }

    #[test]
    fn editing_a_file_reexecutes_only_its_ast() {
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let a = file(&db, "a.nv", "function a() -> Int { 1 }");
        let b = file(&db, "b.nv", "function b() -> Int { 2 }");
        assert_eq!(ast_file(&db, a).functions.len(), 1);
        assert_eq!(ast_file(&db, b).functions.len(), 1);
        assert_eq!(
            executed(&db, &log)
                .iter()
                .filter(|(name, _)| name == "ast_file")
                .count(),
            2,
        );

        a.set_parsed_text(
            &mut db,
            indoc! {r#"
                function a() -> Int { 1 }
                function c() -> Int { 3 }"#}
            .into(),
        );
        assert_eq!(ast_file(&db, a).functions.len(), 2);
        assert_eq!(ast_file(&db, b).functions.len(), 1);
        let added = a.items(&db)[1].id;
        assert_eq!(
            executed(&db, &log),
            [
                ("ast_file".to_owned(), a.as_id()),
                ("item_ast".to_owned(), added.as_id())
            ],
        );
    }

    #[test]
    fn a_body_edit_only_reexecutes_the_edited_item_ast() {
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let text = indoc! {"
            function first() -> Int { 1 }
            function second() -> Int { 2 }
            function third() -> Int { 3 }
        "};
        let source = file(&db, "main.nv", text);
        let ids: Vec<_> = source.items(&db).iter().map(|item| item.id).collect();
        let before: Vec<_> = ids.iter().map(|&id| item_ast(&db, id).clone()).collect();
        executed(&db, &log);

        let offset = text.find('2').unwrap();
        assert!(source.edit_text(&mut db, offset..offset + 1, "21"));
        let after: Vec<_> = source
            .items(&db)
            .iter()
            .map(|item| item_ast(&db, item.id))
            .collect();
        assert_eq!(
            source
                .items(&db)
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(after[0], &before[0]);
        assert_ne!(after[1], &before[1]);
        assert_eq!(after[2], &before[2]);
        assert_eq!(
            executed(&db, &log),
            [("item_ast".to_owned(), ids[1].as_id())]
        );
    }

    #[test]
    fn editing_a_user_file_does_not_reexecute_core_queries() {
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let core = load_core(&mut db).core(&db).files(&db).clone();
        let user = file(&db, "main.nv", "function main() -> Int { 1 }");
        for &file in core.iter().chain([&user]) {
            let _ = ast_file(&db, file);
        }
        assert_eq!(
            executed(&db, &log)
                .iter()
                .filter(|(name, _)| name == "ast_file")
                .count(),
            core.len() + 1,
        );

        user.set_parsed_text(&mut db, "function main() -> Int { 2 }".into());
        for &file in core.iter().chain([&user]) {
            let _ = ast_file(&db, file);
        }
        let edited = user.items(&db)[0].id;
        assert_eq!(
            executed(&db, &log),
            [
                ("item_ast".to_owned(), edited.as_id()),
                ("ast_file".to_owned(), user.as_id())
            ],
        );
    }

    #[test]
    fn core_files_are_the_bundled_sources() {
        let mut db = Database::default();
        let core = load_core(&mut db).core(&db).files(&db).clone();
        assert_eq!(core.len(), nieve_core_lib::SOURCES.len());
        let prelude = core
            .iter()
            .find(|file| file.path(&db).as_path().ends_with("src/prelude.nv"))
            .unwrap();
        assert!(!ast_file(&db, *prelude).inner_annotations.is_empty());
    }

    #[test]
    fn database_handles_move_across_threads() {
        fn assert_send<T: Send>(_: &T) {}
        let db = Database::default();
        assert_send(&db.clone());
    }
}
