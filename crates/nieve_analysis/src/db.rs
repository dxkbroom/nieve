//! The salsa database: inputs and the first tracked queries.
//!
//! The session parses source text itself (with tree-sitter, so an edit can reuse the previous
//! tree) and stores the parse next to the text as one input. Queries start from that parse.
//! Nothing here reads the disk.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use nieve_base::VfsPath;
use salsa::{Durability, Setter};

use crate::{
    ModuleAnalysis, PackageManifests, ParsedSource, analyze_files, analyze_package_with_manifests,
    ast, parse,
};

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

fn parse_text(text: &str) -> Parse {
    Parse::new(parse(text).expect("the Nieve grammar loads"))
}

/// A unit of analysis: a package with the files it sees, or a set of standalone files.
#[salsa::input(debug)]
pub struct PackageData {
    /// The package root, or the directory of standalone files.
    #[returns(ref)]
    pub root: VfsPath,
    /// Every file the analysis reads, including workspace dependencies' files.
    #[returns(ref)]
    pub files: Vec<SourceFile>,
    /// The package layout, or `None` for standalone files.
    #[returns(ref)]
    pub layout: Option<PackageLayout>,
}

/// Where a package's sources live and the manifests that own them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageLayout {
    /// The `src/` directory of the package being analyzed.
    pub source_root: PathBuf,
    /// Manifest text keyed by package root, for every package that owns one of the files.
    pub manifests: PackageManifests,
}

/// Settings shared by the whole session, including the bundled `nv` package.
#[salsa::input(singleton, debug)]
pub struct SessionConfig {
    #[returns(ref)]
    pub core: Vec<SourceFile>,
}

/// Declarations a host application provides. Empty until host packages land.
#[salsa::input(debug)]
pub struct HostApi {
    #[returns(ref)]
    pub files: Vec<SourceFile>,
}

/// The owned AST of a file.
#[salsa::tracked(returns(ref))]
pub fn ast_file(db: &dyn Db, file: SourceFile) -> ast::SourceFile {
    file.parse(db).source().ast(file.text(db))
}

/// Whole-package analysis, computed by the one-pass analyzer from the package's inputs.
///
/// The result is not compared across revisions; any change to an input recomputes it.
#[salsa::tracked(returns(ref), no_eq)]
pub fn package_analysis(db: &dyn Db, package: PackageData) -> ModuleAnalysis {
    let files = package.files(db);
    let inputs: Vec<_> = files
        .iter()
        .map(|file| (file.parse(db).source(), &**file.text(db)))
        .collect();
    match package.layout(db) {
        Some(layout) => analyze_package_with_manifests(
            &inputs,
            files
                .iter()
                .map(|file| file.path(db).as_path().to_owned())
                .collect(),
            &layout.source_root,
            layout.manifests.clone(),
        ),
        None => analyze_files(&inputs),
    }
}

/// Add the bundled `nv` sources as high-durability inputs and record them in the session
/// config.
pub fn load_core(db: &mut dyn Db) -> SessionConfig {
    let core: Vec<_> = nieve_core_lib::SOURCES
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
    SessionConfig::builder(core)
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
            "function a() -> Int { 1 }\nfunction c() -> Int { 3 }".into(),
        );
        assert_eq!(ast_file(&db, a).functions.len(), 2);
        assert_eq!(ast_file(&db, b).functions.len(), 1);
        assert_eq!(executed(&db, &log), [("ast_file".to_owned(), a.as_id())]);
    }

    #[test]
    fn editing_a_user_file_does_not_reexecute_core_queries() {
        let log = Log::default();
        let mut db = Database::with_event_log(log.clone());
        let core = load_core(&mut db).core(&db).clone();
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
        let core = load_core(&mut db).core(&db).clone();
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
