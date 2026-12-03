//! The salsa database: inputs and the first tracked queries.
//!
//! The session parses source text itself (with tree-sitter, so an edit can reuse the previous
//! tree) and stores the parse next to the text as one input. Queries start from that parse.
//! Nothing here reads the disk.

mod bodies;
mod diagnostics;
mod effects;
mod graph;
mod host;
mod items;
mod signatures;

pub use bodies::function_body;
pub use diagnostics::{FileDiagnostics, file_diagnostics, package_diagnostics};
pub use effects::check_function_effects;
pub use graph::{
    Dependency, Manifest, PackageGraph, PackageInputs, ProjectDiagnostic, codes, package_graph,
    package_inputs, package_manifest, workspace_packages,
};
pub use host::{function_host_calls, module_host_calls};
pub use items::{ItemTree, VirtualFile, item_tree, virtual_file};
pub use signatures::{
    CallableKey, CallableKind, FieldData, FunctionId, FunctionSignature, ModuleId, ModuleScope,
    ParameterSignature, StructData, StructId, StructKey, function_signature, module_scope,
    package_functions, package_modules, package_structs, struct_data,
};

use std::sync::{Arc, Mutex};

use nieve_base::VfsPath;
use salsa::{Durability, Setter};

use crate::semantic::SourceText;
use crate::{ModuleAnalysis, ParsedSource, ast, parse};
use bodies::BodyInference;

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
        SourceFile::builder(path, text, parse)
            .durability(durability)
            .new(db)
    }

    /// Replace the text and its parse, keeping the file's durability.
    pub fn set_parsed_text(self, db: &mut dyn Db, text: Arc<str>) {
        let parse = parse_text(&text);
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
        let parse = Parse::new(
            self.parse(db)
                .source()
                .reparse(&old, range, replacement, &text)
                .expect("the Nieve grammar loads"),
        );
        self.set_text(db).to(text.into());
        self.set_parse(db).to(parse);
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

/// The owned AST of a file.
#[salsa::tracked(returns(ref))]
pub fn ast_file(db: &dyn Db, file: SourceFile) -> ast::SourceFile {
    file.parse(db).source().ast(file.text(db))
}

/// The package-level part of analysis: modules, declarations, signatures, imports, operations,
/// constants and parameter defaults, computed from the item trees of the package's inputs.
///
/// Item trees leave bodies out, so editing inside a body does not re-run this query.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn package_scope(db: &dyn Db, package: PackageData) -> ScopedPackage {
    let inputs = package_inputs(db, package);
    let trees: Vec<_> = inputs
        .files
        .iter()
        .map(|&file| item_tree(db, file))
        .collect();
    let files: Vec<_> = trees
        .iter()
        .map(|tree| (&tree.ast, SourceText::Pieces(&tree.text)))
        .collect();
    let core = crate::semantic::CoreLibrary::parse();
    let core = Arc::new(crate::semantic::CoreTypes::new(&core.asts()));
    let (scope, models) = crate::semantic::analyze_scope(&files, &inputs.origins, &core);
    let modules = inputs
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
        .collect();
    let keys = scope.keys(modules);
    ScopedPackage {
        scope,
        models,
        keys,
    }
}

/// The result of [`package_scope`]: the scope bodies resolve against, and each file's model
/// before bodies.
pub(crate) struct ScopedPackage {
    pub(crate) scope: crate::semantic::PackageScope,
    pub(crate) models: Vec<crate::semantic::SemanticModel>,
    /// Stable keys of the scope's callables and structs.
    pub(crate) keys: crate::semantic::ScopeKeys,
}

/// Whole-package analysis: the package scope, then each body's [`infer_body`](bodies::infer_body)
/// result in declaration order, then each callable's
/// [`function_effects`](effects::function_effects) to label and check them. Positions are
/// absolute.
///
/// The result is not compared across revisions; any change to an input recomputes it.
#[salsa::tracked(returns(ref), no_eq)]
pub fn package_analysis(db: &dyn Db, package: PackageData) -> ModuleAnalysis {
    let inputs = package_inputs(db, package);
    let ScopedPackage { scope, models, .. } = package_scope(db, package);
    let files: Vec<_> = inputs
        .files
        .iter()
        .map(|&file| virtual_file(db, file))
        .collect();
    let mut models = models.clone();
    for &function in package_functions(db, package) {
        if let BodyInference(Some(body)) = bodies::infer_body(db, function)
            && let Some(index) = function.position(db)
        {
            models[scope.declaration_file(index)].append_body(body);
        }
    }
    let effects: Vec<_> = (0..scope.function_count())
        .map(|index| effects::function_effects(db, FunctionId::at(db, package, index)).clone())
        .collect();
    scope.finish_with(&mut models, &effects);
    for (file, model) in models.iter_mut().enumerate() {
        model.map_positions(file, &|file, position| files[file].absolute(position));
    }
    let parsed: Vec<_> = inputs
        .files
        .iter()
        .map(|file| file.parse(db).source())
        .collect();
    ModuleAnalysis::from_models(
        &parsed,
        models,
        inputs.origins.clone(),
        analysis_paths(db, package),
    )
}

/// The one-pass analyzer over the same inputs as [`package_analysis`], kept to check the
/// query-based analysis against it.
#[doc(hidden)]
pub fn legacy_package_analysis(db: &dyn Db, package: PackageData) -> ModuleAnalysis {
    let inputs = package_inputs(db, package);
    let files: Vec<_> = inputs
        .files
        .iter()
        .map(|file| (file.parse(db).source(), &**file.text(db)))
        .collect();
    crate::semantic::analyze_modules(&files, &inputs.origins, analysis_paths(db, package))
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
    SessionConfig::builder(core, Vec::new(), Vec::new())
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

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use std::sync::{Arc, Mutex};

    use nieve_base::VfsPath;
    use salsa::plumbing::AsId;
    use salsa::{Database as _, Durability, EventKind, Id};

    use super::{Database, SourceFile, ast_file, load_core};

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
    fn editing_a_file_reexecutes_only_its_ast() {
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let a = file(&db, "a.nv", "function a() -> Int { 1 }");
        let b = file(&db, "b.nv", "function b() -> Int { 2 }");
        assert_eq!(ast_file(&db, a).functions.len(), 1);
        assert_eq!(ast_file(&db, b).functions.len(), 1);
        assert_eq!(executed(&db, &log).len(), 2);

        a.set_parsed_text(
            &mut db,
            indoc! {r#"
                function a() -> Int { 1 }
                function c() -> Int { 3 }"#}
            .into(),
        );
        assert_eq!(ast_file(&db, a).functions.len(), 2);
        assert_eq!(ast_file(&db, b).functions.len(), 1);
        assert_eq!(executed(&db, &log), [("ast_file".to_owned(), a.as_id())]);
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
        assert_eq!(executed(&db, &log).len(), core.len() + 1);

        user.set_parsed_text(&mut db, "function main() -> Int { 2 }".into());
        for &file in core.iter().chain([&user]) {
            let _ = ast_file(&db, file);
        }
        assert_eq!(executed(&db, &log), [("ast_file".to_owned(), user.as_id())]);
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
        assert!(!ast_file(&db, *prelude).exports.is_empty());
    }

    #[test]
    fn database_handles_move_across_threads() {
        fn assert_send<T: Send>(_: &T) {}
        let db = Database::default();
        assert_send(&db.clone());
    }
}
