//! The long-lived analysis session and the snapshots it hands out.
//!
//! A [`Session`] owns the analysis database and is the only writer: it reads files through a
//! [`Vfs`], parses them, and stores text and parse as inputs. A [`Snapshot`] is a cloned,
//! read-only database handle that can move to another thread. Writing to the session cancels
//! queries still running on older snapshots; their methods then return [`Cancelled`].

use std::{
    collections::HashMap,
    io,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::Arc,
};

use nieve_analysis::{
    Diagnostic, FileId, ModuleAnalysis, Package, ParsedSource,
    db::{self, Database, PackageLayout, SessionConfig},
};
use nieve_base::VfsPath;
use salsa::{Durability, Setter};

pub use nieve_analysis::db::{PackageData, SourceFile};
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
    core: SessionConfig,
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
        let core = db::load_core(&mut db);
        Self {
            db,
            vfs,
            files: HashMap::new(),
            packages: HashMap::new(),
            core,
        }
    }

    /// The bundled `nv` modules.
    pub fn core_files(&self) -> &[SourceFile] {
        self.core.core(&self.db)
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

    /// Read `path` through the VFS unless the session already has it, and return its input.
    pub fn load_file(&mut self, path: &Path) -> io::Result<SourceFile> {
        let path = VfsPath::new(path)?;
        if let Some(&file) = self.files.get(&path) {
            return Ok(file);
        }
        let text = self.vfs.read_to_string(path.as_path())?;
        Ok(self.set_file_text(path, text.into()))
    }

    /// The input for `path`, if the session has loaded it.
    pub fn file(&self, path: &VfsPath) -> Option<SourceFile> {
        self.files.get(path).copied()
    }

    /// Create or update the analysis unit rooted at `root`.
    pub fn set_package(
        &mut self,
        root: VfsPath,
        files: Vec<SourceFile>,
        layout: Option<PackageLayout>,
    ) -> PackageData {
        if let Some(&package) = self.packages.get(&root) {
            if *package.files(&self.db) != files {
                package.set_files(&mut self.db).to(files);
            }
            if *package.layout(&self.db) != layout {
                package.set_layout(&mut self.db).to(layout);
            }
            return package;
        }
        let package = PackageData::new(&self.db, root.clone(), files, layout);
        self.packages.insert(root, package);
        package
    }

    /// Load the package at `root` with the files of its workspace dependencies and the manifests
    /// that own them. Two spellings of the same directory yield the same package.
    pub fn load_package(&mut self, root: &Path) -> io::Result<PackageData> {
        let package = Package::at(root)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{}: no package.nv", root.display()),
            )
        })?;
        let paths = package.analysis_source_files()?;
        self.load_package_files(root, &paths)
    }

    /// Load the package at `root` as an analysis unit over exactly `paths`, for example the
    /// package's own files plus a loose file being checked in its context.
    pub fn load_package_files(
        &mut self,
        root: &Path,
        paths: &[PathBuf],
    ) -> io::Result<PackageData> {
        let root = VfsPath::canonical(root)?;
        let files = self.load_files(paths)?;
        let source_root = root.as_path().join("src");
        let manifests = nieve_analysis::read_manifests(paths, &source_root);
        Ok(self.set_package(
            root,
            files,
            Some(PackageLayout {
                source_root,
                manifests,
            }),
        ))
    }

    /// Load `paths` as standalone files that see each other and the bundled package, but no
    /// package manifest. The unit is identified by `directory`.
    pub fn load_standalone(
        &mut self,
        directory: &Path,
        paths: &[PathBuf],
    ) -> io::Result<PackageData> {
        let files = self.load_files(paths)?;
        Ok(self.set_package(VfsPath::new(directory)?, files, None))
    }

    fn load_files(&mut self, paths: &[PathBuf]) -> io::Result<Vec<SourceFile>> {
        paths.iter().map(|path| self.load_file(path)).collect()
    }

    /// A read-only view of the current inputs that can move to another thread.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            db: self.db.clone(),
        }
    }

    #[cfg(test)]
    fn with_event_log(vfs: Box<dyn Vfs>, log: Arc<std::sync::Mutex<Vec<salsa::Event>>>) -> Self {
        Self::with_database(Database::with_event_log(log), vfs)
    }
}

/// A read-only database handle. Queries return [`Cancelled`] once the session has changed an
/// input after this snapshot was taken.
pub struct Snapshot {
    db: Database,
}

impl Snapshot {
    /// The analysis of a package or a set of standalone files.
    pub fn analysis(&self, package: PackageData) -> Result<&ModuleAnalysis, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| db::package_analysis(&self.db, package)))
    }

    /// Diagnostics for `file` as analyzed within `package`, or `None` if the package does not
    /// contain the file.
    pub fn diagnostics(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Option<Vec<Diagnostic>>, Cancelled> {
        let index = package
            .files(&self.db)
            .iter()
            .position(|&other| other == file);
        let Some(index) = index else {
            return Ok(None);
        };
        Ok(Some(
            self.analysis(package)?
                .diagnostics(FileId::new(index))
                .to_vec(),
        ))
    }

    /// The text of `file`.
    pub fn text(&self, file: SourceFile) -> Arc<str> {
        file.text(&self.db).clone()
    }

    /// The parse of `file`.
    pub fn parse(&self, file: SourceFile) -> &ParsedSource {
        file.parse(&self.db).source()
    }

    /// The path of `file`.
    pub fn path(&self, file: SourceFile) -> &VfsPath {
        file.path(&self.db)
    }

    /// The files of `package`, in analysis order.
    pub fn package_files(&self, package: PackageData) -> &[SourceFile] {
        package.files(&self.db)
    }

    /// The owned AST of `file`.
    pub fn ast(&self, file: SourceFile) -> Result<&nieve_analysis::ast::SourceFile, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| db::ast_file(&self.db, file)))
    }
}

#[cfg(test)]
mod tests;
