//! Database-backed analysis for unit tests: sources in, the `package_analysis` query out. Tests
//! analyze code exactly as the session does, with no second path to keep in step.

use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
};

use nieve_base::VfsPath;
use salsa::{Durability, Setter};

use crate::db::{
    Database, PackageData, PackageKind, SessionConfig, SourceFile, WorkspaceData, load_core,
    package_analysis, package_inputs,
};
use crate::{
    CallSignatureHelp, Completion, Diagnostic, FileId, ModuleAnalysis, ParsedSource, SemanticModel,
    Speculation,
};

/// One analyzed unit: a package or a set of detached files, with the bundled package.
pub(crate) struct Analyzed {
    db: Database,
    package: PackageData,
}

impl Analyzed {
    /// One file outside any package.
    pub(crate) fn source(source: &str) -> Self {
        Self::detached(&[source])
    }

    /// Files outside any package, analyzed together in this order. They see each other's
    /// declarations.
    pub(crate) fn detached(sources: &[&str]) -> Self {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let files = sources
            .iter()
            .enumerate()
            .map(|(index, text)| file(&db, format!("/detached/{index}.nv"), text))
            .collect();
        let package = PackageData::new(
            &db,
            VfsPath::in_memory("/detached"),
            PackageKind::Detached,
            None,
            files,
        );
        config.set_packages(&mut db).to(vec![package]);
        Self { db, package }
    }

    /// The package at `root` in a tree of files read with [`read_tree`].
    pub(crate) fn tree(files: &BTreeMap<PathBuf, String>, root: &Path) -> Self {
        let files: Vec<_> = files
            .iter()
            .map(|(path, text)| (path.to_str().unwrap(), text.as_str()))
            .collect();
        Self::package(&files, root.to_str().unwrap())
    }

    /// The package at `root` in an in-memory tree of `files` (absolute path and text). A
    /// directory with a `package.nv` is a package of the `.nv` files under its `src/` and
    /// `test/`; a directory with a `workspace.nv` is a workspace of the packages below it.
    pub(crate) fn package(files: &[(&str, &str)], root: &str) -> Self {
        let mut db = Database::default();
        let config = load_core(&mut db);
        let directory = |path: &str| Path::new(path).parent().unwrap().to_owned();
        let roots: Vec<_> = files
            .iter()
            .filter(|(path, _)| path.ends_with("/package.nv"))
            .map(|(path, _)| directory(path))
            .collect();
        let packages: Vec<_> = roots
            .iter()
            .map(|package_root| {
                let mut sources: Vec<_> = files
                    .iter()
                    .filter(|(path, _)| {
                        let path = Path::new(path);
                        ["src", "test"]
                            .iter()
                            .any(|tree| path.starts_with(package_root.join(tree)))
                            && !roots.iter().any(|other| {
                                other != package_root
                                    && other.starts_with(package_root)
                                    && path.starts_with(other)
                            })
                    })
                    .collect();
                sources.sort_by_key(|(path, _)| *path);
                let manifest = files
                    .iter()
                    .find(|(path, _)| Path::new(path) == package_root.join("package.nv"))
                    .map(|(path, text)| file(&db, path, text));
                PackageData::new(
                    &db,
                    VfsPath::in_memory(package_root.clone()),
                    PackageKind::User,
                    manifest,
                    sources
                        .into_iter()
                        .map(|(path, text)| file(&db, path, text))
                        .collect(),
                )
            })
            .collect();
        let workspaces = files
            .iter()
            .filter(|(path, _)| path.ends_with("/workspace.nv"))
            .map(|(path, text)| {
                let workspace_root = directory(path);
                let members = packages
                    .iter()
                    .copied()
                    .filter(|package| package.root(&db).as_path().starts_with(&workspace_root))
                    .collect();
                WorkspaceData::new(
                    &db,
                    VfsPath::in_memory(workspace_root.clone()),
                    Some(file(&db, path, text)),
                    members,
                )
            })
            .collect();
        let package = *packages
            .iter()
            .find(|package| package.root(&db).as_path() == Path::new(root))
            .expect("a package.nv at the analyzed root");
        config.set_packages(&mut db).to(packages);
        config.set_workspaces(&mut db).to(workspaces);
        Self { db, package }
    }

    pub(crate) fn analysis(&self) -> &ModuleAnalysis {
        package_analysis(&self.db, self.package)
    }

    /// Every input's parse and text, in analysis order: the unit's files, then the bundled
    /// modules.
    pub(crate) fn sources(&self) -> Vec<(&ParsedSource, &str)> {
        package_inputs(&self.db, self.package)
            .files
            .iter()
            .map(|file| (file.parse(&self.db).source(), &**file.text(&self.db)))
            .collect()
    }

    /// The input whose path ends with `suffix`.
    pub(crate) fn file(&self, suffix: &str) -> FileId {
        let index = package_inputs(&self.db, self.package)
            .files
            .iter()
            .position(|file| file.path(&self.db).as_path().ends_with(suffix))
            .unwrap_or_else(|| panic!("no input ends with {suffix}"));
        FileId::new(index)
    }

    /// A private copy of the inputs for analyzing edits.
    pub(crate) fn speculation(&self) -> impl Speculation + '_ {
        crate::db::Fork::new(&self.db, self.package)
    }

    /// The first file's diagnostics, syntax errors included.
    pub(crate) fn diagnostics(&self) -> Vec<Diagnostic> {
        self.analysis().diagnostics(FileId::new(0)).to_vec()
    }

    pub(crate) fn edit_bundled(&mut self, mut edit: impl FnMut(&str) -> String) {
        let core = SessionConfig::get(&self.db).core(&self.db);
        for file in core.files(&self.db).clone() {
            let old = file.text(&self.db);
            let new = edit(old);
            if old.as_ref() != new {
                file.set_parsed_text(&mut self.db, new.into());
            }
        }
    }

    /// The first file's semantic model.
    pub(crate) fn model(&self) -> &SemanticModel {
        self.analysis().model(0)
    }

    /// The symbol at `offset` in the first file.
    pub(crate) fn symbol_at(&self, offset: usize) -> Option<crate::Symbol> {
        self.model().symbol_at(offset)
    }

    /// Spans in the first file that refer to the symbol at `offset`.
    pub(crate) fn references_at(
        &self,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<Range<usize>> {
        self.model().references_at(offset, include_declaration)
    }

    /// The spans in the first file that renaming the symbol at `offset` edits, or `None` if
    /// the rename would change what a name refers to.
    pub(crate) fn rename(&self, offset: usize, new_name: &str) -> Option<Vec<Range<usize>>> {
        let edits = self.analysis().rename_spans(
            &self.sources(),
            &mut self.speculation(),
            FileId::new(0),
            offset,
            new_name,
        )?;
        Some(
            edits
                .into_iter()
                .filter(|(file, _)| file.index() == 0)
                .map(|(_, span)| span)
                .collect(),
        )
    }

    pub(crate) fn completions(&self, offset: usize) -> Vec<Completion<'_>> {
        self.analysis()
            .completions(&self.sources(), FileId::new(0), offset)
    }

    pub(crate) fn call_signature(&self, offset: usize) -> Option<CallSignatureHelp<'_>> {
        self.analysis()
            .call_signature(&self.sources(), FileId::new(0), offset)
    }
}

/// Every `.nv` file under `root`, by path.
pub(crate) fn read_tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "nv") {
                let text = std::fs::read_to_string(&path).unwrap();
                files.insert(path, text);
            }
        }
    }
    files
}

/// The diagnostics of one detached file.
pub(crate) fn diagnostics(source: &str) -> Vec<Diagnostic> {
    Analyzed::source(source).diagnostics()
}

fn file(db: &Database, path: impl AsRef<Path>, text: &str) -> SourceFile {
    SourceFile::parsed(
        db,
        VfsPath::in_memory(path.as_ref().to_owned()),
        text.into(),
        Durability::LOW,
    )
}
