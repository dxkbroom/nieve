//! The long-lived analysis session and the snapshots it hands out.
//!
//! A [`Session`] owns the analysis database and is the only writer: it discovers packages and
//! workspaces, reads files through a [`Vfs`], parses them, and stores text and parse as inputs.
//! A [`Snapshot`] is a cloned, read-only database handle that can move to another thread.
//! Writing to the session cancels queries still running on older snapshots; their methods then
//! return [`Cancelled`].

mod discovery;
mod host;
mod run;

use std::{
    collections::HashMap,
    io,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::Arc,
};

use nieve_analysis::{
    Diagnostic, ModuleAnalysis, ParsedSource,
    db::{self, Database, PackageGraph, SessionConfig},
};
use salsa::{Durability, Setter};

pub use nieve_analysis::db::{
    DiagnosticReport, Host, HostOp, PackageData, PackageKind, ProjectDiagnostic, RunError,
    RunLimits, RunValue, SourceFile, WorkspaceData,
};
pub use nieve_base::VfsPath;
pub use salsa::Cancelled;

/// Where the session reads file text from.
pub trait Vfs: Send {
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
}

/// Reads files from the local filesystem.
pub struct StdVfs;

impl Vfs for StdVfs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }
}

/// The single writer of analysis inputs.
pub struct Session {
    db: Database,
    vfs: Box<dyn Vfs>,
    files: HashMap<VfsPath, SourceFile>,
    packages: HashMap<VfsPath, PackageData>,
    workspaces: HashMap<VfsPath, WorkspaceData>,
    host_packages: HashMap<String, db::HostPackage>,
    config: SessionConfig,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// A session that reads from the local filesystem.
    pub fn new() -> Self {
        Self::with_vfs(Box::new(StdVfs))
    }

    /// A session that reads files through `vfs`. The bundled `nv` package is loaded with high
    /// durability.
    pub fn with_vfs(vfs: Box<dyn Vfs>) -> Self {
        Self::with_database(Database::default(), vfs)
    }

    fn with_database(mut db: Database, vfs: Box<dyn Vfs>) -> Self {
        let config = db::load_core(&mut db);
        Self {
            db,
            vfs,
            files: HashMap::new(),
            packages: HashMap::new(),
            workspaces: HashMap::new(),
            host_packages: HashMap::new(),
            config,
        }
    }

    /// The bundled `nv` package.
    pub fn core(&self) -> PackageData {
        self.config.core(&self.db)
    }

    /// Supply the contents of a named compile-time resource. A name is looked up in this
    /// session and does not grant access to a filesystem path.
    pub fn set_resource(&mut self, name: String, text: Arc<str>) {
        let current = self.config.resources(&self.db);
        if current.get(&name) == Some(&text) {
            return;
        }
        let mut resources = current.clone();
        resources.insert(name, text);
        self.config.set_resources(&mut self.db).to(resources);
    }

    /// Remove a resource so future searches report it as missing.
    pub fn remove_resource(&mut self, name: &str) {
        let current = self.config.resources(&self.db);
        if !current.contains_key(name) {
            return;
        }
        let mut resources = current.clone();
        resources.remove(name);
        self.config.set_resources(&mut self.db).to(resources);
    }

    /// Set the text of `path`, creating the file input on first use. The session parses the text.
    /// Setting the same text again changes nothing.
    pub fn set_file_text(&mut self, path: VfsPath, text: Arc<str>) -> SourceFile {
        if let Some(&file) = self.files.get(&path) {
            if *file.text(&self.db) != text {
                file.set_parsed_text(&mut self.db, text);
            }
            return file;
        }
        let file = SourceFile::parsed(&self.db, path.clone(), text, Durability::LOW);
        self.files.insert(path, file);
        file
    }

    /// Replace byte `range` of `path`'s text with `replacement` and reparse incrementally. Returns
    /// the file, or `None` if the session has no such file or `range` is not on character
    /// boundaries of its text.
    pub fn edit_file(
        &mut self,
        path: &VfsPath,
        range: std::ops::Range<usize>,
        replacement: &str,
    ) -> Option<SourceFile> {
        let file = self.file(path)?;
        file.edit_text(&mut self.db, range, replacement)
            .then_some(file)
    }

    /// Re-read `path` through the VFS if the session has it, for example after it changed on
    /// disk or an editor closed it. Returns the file, or `None` if it is unknown or unreadable.
    pub fn reload_file(&mut self, path: &VfsPath) -> Option<SourceFile> {
        self.file(path)?;
        let text = self.vfs.read_to_string(path.as_path()).ok()?;
        Some(self.set_file_text(path.clone(), text.into()))
    }

    /// Replace the own files of `package`, keeping its root, kind and manifest.
    pub fn set_package_files(&mut self, package: PackageData, files: Vec<SourceFile>) {
        let root = package.root(&self.db).clone();
        let kind = package.kind(&self.db);
        let manifest = package.manifest(&self.db);
        self.set_package(root, kind, manifest, files);
    }

    /// Forget the package rooted at `root`. Its files stay loaded.
    pub fn remove_package(&mut self, root: &VfsPath) {
        if self.packages.remove(root).is_some() {
            self.update_config();
        }
    }

    /// Read `path` through the VFS unless the session already has it, and return its input.
    /// Errors name `path` as given.
    pub fn load_file(&mut self, path: &Path) -> io::Result<SourceFile> {
        let with_path =
            |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", path.display()));
        let key = VfsPath::new(path).map_err(with_path)?;
        if let Some(&file) = self.files.get(&key) {
            return Ok(file);
        }
        let text = self.vfs.read_to_string(key.as_path()).map_err(with_path)?;
        Ok(self.set_file_text(key, text.into()))
    }

    /// The input for `path`, if the session has loaded it.
    pub fn file(&self, path: &VfsPath) -> Option<SourceFile> {
        self.files.get(path).copied()
    }

    /// The package rooted at `root`, if the session has loaded it.
    pub fn package(&self, root: &VfsPath) -> Option<PackageData> {
        self.packages.get(root).copied()
    }

    /// Create or update the package rooted at `root`. Files are kept sorted by path.
    pub fn set_package(
        &mut self,
        root: VfsPath,
        kind: PackageKind,
        manifest: Option<SourceFile>,
        mut files: Vec<SourceFile>,
    ) -> PackageData {
        files.sort_by(|left, right| left.path(&self.db).cmp(right.path(&self.db)));
        files.dedup();
        let package = if let Some(&package) = self.packages.get(&root) {
            if package.kind(&self.db) != kind {
                package.set_kind(&mut self.db).to(kind);
            }
            if package.manifest(&self.db) != manifest {
                package.set_manifest(&mut self.db).to(manifest);
            }
            if *package.files(&self.db) != files {
                package.set_files(&mut self.db).to(files);
            }
            package
        } else {
            let package = PackageData::new(&self.db, root.clone(), kind, manifest, files);
            self.packages.insert(root, package);
            package
        };
        self.update_config();
        package
    }

    /// Create or update the workspace rooted at `root`.
    pub fn set_workspace(
        &mut self,
        root: VfsPath,
        manifest: Option<SourceFile>,
        members: Vec<PackageData>,
    ) -> WorkspaceData {
        let workspace = if let Some(&workspace) = self.workspaces.get(&root) {
            if workspace.manifest(&self.db) != manifest {
                workspace.set_manifest(&mut self.db).to(manifest);
            }
            if *workspace.members(&self.db) != members {
                workspace.set_members(&mut self.db).to(members);
            }
            workspace
        } else {
            let workspace = WorkspaceData::new(&self.db, root.clone(), manifest, members);
            self.workspaces.insert(root, workspace);
            workspace
        };
        self.update_config();
        workspace
    }

    /// Add `paths` to a package's files, for example a loose file checked in the context of the
    /// package whose source tree contains it.
    pub fn include_files(&mut self, package: PackageData, paths: &[PathBuf]) -> io::Result<()> {
        let mut files = package.files(&self.db).clone();
        for path in paths {
            files.push(self.load_file(path)?);
        }
        let root = package.root(&self.db).clone();
        let kind = package.kind(&self.db);
        let manifest = package.manifest(&self.db);
        self.set_package(root, kind, manifest, files);
        Ok(())
    }

    /// Load `paths` as detached files: they see the bundled package and each other, but belong
    /// to no package. The unit is identified by `directory`.
    pub fn load_detached(
        &mut self,
        directory: &Path,
        paths: &[PathBuf],
    ) -> io::Result<PackageData> {
        let files = paths
            .iter()
            .map(|path| self.load_file(path))
            .collect::<io::Result<_>>()?;
        Ok(self.set_package(VfsPath::new(directory)?, PackageKind::Detached, None, files))
    }

    /// A read-only view of the current inputs that can move to another thread.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            db: self.db.clone(),
            config: self.config,
        }
    }

    fn update_config(&mut self) {
        let mut packages: Vec<_> = self.packages.iter().collect();
        packages.sort_by(|left, right| left.0.cmp(right.0));
        let packages: Vec<_> = packages.into_iter().map(|(_, &package)| package).collect();
        let mut workspaces: Vec<_> = self.workspaces.iter().collect();
        workspaces.sort_by(|left, right| left.0.cmp(right.0));
        let workspaces: Vec<_> = workspaces
            .into_iter()
            .map(|(_, &workspace)| workspace)
            .collect();
        if *self.config.packages(&self.db) != packages {
            self.config
                .set_packages(&mut self.db)
                .with_durability(Durability::LOW)
                .to(packages);
        }
        if *self.config.workspaces(&self.db) != workspaces {
            self.config
                .set_workspaces(&mut self.db)
                .with_durability(Durability::LOW)
                .to(workspaces);
        }
    }

    #[cfg(test)]
    fn with_event_log(vfs: Box<dyn Vfs>, log: Arc<std::sync::Mutex<Vec<salsa::Event>>>) -> Self {
        Self::with_database(Database::with_event_log(log), vfs)
    }
}

/// A read-only database handle. Queries return [`Cancelled`] once the session has changed an
/// input after this snapshot was taken. Clone it to hand the same inputs to another thread.
#[derive(Clone)]
pub struct Snapshot {
    db: Database,
    config: SessionConfig,
}

impl Snapshot {
    /// The analysis of a package together with its dependencies, or of detached files.
    pub fn analysis(&self, package: PackageData) -> Result<&ModuleAnalysis, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| db::package_analysis(&self.db, package)))
    }

    /// Diagnostics for `file` as analyzed within `package`, or `None` if that analysis does not
    /// read the file.
    pub fn diagnostics(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Option<Vec<Diagnostic>>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::file_diagnostics(&self.db, package, file).clone()
        }))
    }

    /// Includes matched diagnostic assertions for documentation and execution checks.
    pub fn diagnostic_report(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Option<DiagnosticReport>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::diagnostic_report(&self.db, package, file)
        }))
    }

    /// A diagnostic assertion checks a negative example. It cannot make invalid code runnable.
    pub fn execution_diagnostics(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Option<Vec<Diagnostic>>, Cancelled> {
        Ok(self.diagnostic_report(package, file)?.map(|mut report| {
            report
                .reported
                .extend(report.expected.into_iter().filter(|d| !d.is_warning()));
            report.reported
        }))
    }

    /// Semantic diagnostics for `file` before in-source lint attributes change their levels.
    pub fn diagnostics_before_lints(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Option<Vec<Diagnostic>>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::file_diagnostics_before_lints(&self.db, package, file).clone()
        }))
    }

    /// The resolved package graph of everything the session has loaded.
    pub fn graph(&self) -> Result<&PackageGraph, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::package_graph(&self.db, self.config)
        }))
    }

    /// Manifest and workspace errors that concern `package`: those in its own manifest and in
    /// the manifests of the workspaces that list it.
    pub fn project_diagnostics(
        &self,
        package: PackageData,
    ) -> Result<Vec<ProjectDiagnostic>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let mut files: Vec<_> = package.manifest(&self.db).into_iter().collect();
            for &workspace in self.config.workspaces(&self.db) {
                if db::workspace_packages(&self.db, workspace).contains(&package) {
                    files.extend(workspace.manifest(&self.db));
                }
            }
            db::package_graph(&self.db, self.config)
                .diagnostics()
                .iter()
                .filter(|diagnostic| files.contains(&diagnostic.file))
                .cloned()
                .collect()
        }))
    }

    /// The text of `file`.
    pub fn text(&self, file: SourceFile) -> Arc<str> {
        file.text(&self.db).clone()
    }

    /// The text of `file`, borrowed from the snapshot.
    pub fn source_text(&self, file: SourceFile) -> &str {
        file.text(&self.db)
    }

    /// The parse of `file`.
    pub fn parse(&self, file: SourceFile) -> &ParsedSource {
        file.parse(&self.db).source()
    }

    /// The path of `file`.
    pub fn path(&self, file: SourceFile) -> &VfsPath {
        file.path(&self.db)
    }

    /// Every file the analysis of `package` reads, in input order: its own files, its
    /// dependencies' files and the bundled modules.
    pub fn package_inputs(&self, package: PackageData) -> Result<&[SourceFile], Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::package_inputs(&self.db, package).files.as_slice()
        }))
    }

    /// The package's own files, sorted by path.
    pub fn package_files(&self, package: PackageData) -> &[SourceFile] {
        package.files(&self.db)
    }

    /// The owned AST of `file`.
    pub fn ast(&self, file: SourceFile) -> Result<&nieve_analysis::ast::SourceFile, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| db::ast_file(&self.db, file)))
    }

    /// Every declared callable of `package` (and packages it sees), in declaration order.
    pub fn package_functions(
        &self,
        package: PackageData,
    ) -> Result<Vec<db::FunctionId<'_>>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::package_functions(&self.db, package).clone()
        }))
    }

    /// Owned HIR for one checked callable, or `None` when it has no body.
    pub fn function_hir(
        &self,
        function: db::FunctionId<'_>,
    ) -> Result<Option<std::sync::Arc<nieve_ir::HirFunction>>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::function_hir(&self.db, function).clone()
        }))
    }

    /// Body-free signature of a callable.
    pub fn function_signature(
        &self,
        function: db::FunctionId<'_>,
    ) -> Result<Option<nieve_analysis::db::FunctionSignature>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            db::function_signature(&self.db, function).clone()
        }))
    }
}

mod ide;

pub use host::{HostApiError, HostModuleSource, HostPackageSource, host_module_path};
pub use ide::{ConstantRename, Declaration, FilePosition, Location};
pub use nieve_analysis::db::{CallableKey, CallableKind};

#[cfg(test)]
mod bundled_copy_tests;
#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod diagnostics_tests;
#[cfg(test)]
mod effect_tests;
#[cfg(test)]
mod graph_tests;
#[cfg(test)]
mod host_tests;
#[cfg(test)]
mod ide_tests;
#[cfg(test)]
mod latency_tests;
#[cfg(test)]
mod scope_tests;
#[cfg(test)]
mod signature_tests;
#[cfg(test)]
mod string_tooling_tests;
#[cfg(test)]
mod tests;
