//! Package and workspace discovery on disk. This is the only part of the session that lists
//! directories; file text still goes through the [`Vfs`](crate::Vfs).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use nieve_analysis::Package;
use nieve_base::VfsPath;

use crate::{PackageData, PackageKind, Session, WorkspaceData};

const PACKAGE_MANIFEST: &str = "copo.nv";
const WORKSPACE_MANIFEST: &str = "workspace.nv";

impl Session {
    /// Whether this copo is the bundled standard library on disk.
    pub fn is_bundled_copo(&self, package: PackageData) -> bool {
        package.kind(&self.db) == PackageKind::BundledCopy
    }

    /// The name used for this copo in the package graph.
    pub fn copo_name(&self, package: PackageData) -> String {
        nieve_analysis::db::package_manifest(&self.db, package)
            .name
            .clone()
    }

    /// Load the package at `root`, and the workspace that contains it with every member, so that
    /// `source: workspace()` dependencies resolve. Two spellings of the same directory yield the
    /// same package. A package that is already loaded is returned as is.
    pub fn load_package(&mut self, root: &Path) -> io::Result<PackageData> {
        let root = VfsPath::canonical(root)?;
        if let Some(package) = self.package(&root) {
            return Ok(package);
        }
        let package = self.read_package(&root)?;
        if let Some(workspace) = root
            .as_path()
            .ancestors()
            .find(|directory| directory.join(WORKSPACE_MANIFEST).is_file())
        {
            self.load_workspace(workspace)?;
        }
        Ok(package)
    }

    /// Load the workspace at `root` with its member packages: directories under `copos/`, `packages/` or
    /// directly under the root that contain a `copo.nv`. A workspace inside another workspace
    /// loads the outer one as well, so the nesting is reported.
    pub fn load_workspace(&mut self, root: &Path) -> io::Result<WorkspaceData> {
        let root = VfsPath::canonical(root)?;
        if let Some(&workspace) = self.workspaces.get(&root) {
            return Ok(workspace);
        }
        let manifest = self.load_file(&root.as_path().join(WORKSPACE_MANIFEST))?;
        let workspace = self.set_workspace(root.clone(), Some(manifest), Vec::new());
        let mut members = Vec::new();
        for directory in member_directories(root.as_path())? {
            let directory = VfsPath::canonical(&directory)?;
            let member = match self.package(&directory) {
                Some(member) => member,
                None => self.read_package(&directory)?,
            };
            members.push(member);
        }
        self.set_workspace(root.clone(), Some(manifest), members);
        if let Some(outer) = root
            .as_path()
            .ancestors()
            .skip(1)
            .find(|directory| directory.join(WORKSPACE_MANIFEST).is_file())
        {
            self.load_workspace(outer)?;
        }
        Ok(workspace)
    }

    /// Workspace members in deterministic root order, with their configuration roots.
    pub fn workspace_members(&self, workspace: WorkspaceData) -> Vec<(PackageData, PathBuf)> {
        nieve_analysis::db::workspace_packages(&self.db, workspace)
            .iter()
            .map(|&member| (member, member.root(&self.db).as_path().to_owned()))
            .collect()
    }

    fn read_package(&mut self, root: &VfsPath) -> io::Result<PackageData> {
        let package = Package::at(root.as_path())?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{}: no {PACKAGE_MANIFEST}", root.as_path().display()),
            )
        })?;
        let manifest = self.load_file(&root.as_path().join(PACKAGE_MANIFEST))?;
        let files = package
            .source_files()?
            .iter()
            .map(|path| self.load_file(path))
            .collect::<io::Result<_>>()?;
        let kind = if self.is_bundled_copy(root) {
            PackageKind::BundledCopy
        } else {
            PackageKind::User
        };
        Ok(self.set_package(root.clone(), kind, Some(manifest), files))
    }

    /// Whether the package at `root` is an on-disk copy of the bundled `nv` package, which
    /// analysis then treats as the bundled package itself rather than as a user package that
    /// happens to be called `nv`.
    ///
    /// The manifest must be the bundled one, and the location must be one the bundle can be
    /// found at:
    ///
    /// - The checkout that built this binary. Its sources are meant to be edited in place, so
    ///   their text is not compared.
    /// - A cache copy laid out as `.../nieve/core/<build>/`. Nothing stops another package from
    ///   living at a path like that, so every source must also match the compiled-in text.
    ///
    /// Any other package named `nv`, or one that asks for the bundled permissions, stays a user
    /// package and is rejected as before.
    fn is_bundled_copy(&self, root: &VfsPath) -> bool {
        let bundle = nieve_analysis::bundled_package();
        let root = root.as_path();
        let reads = |relative: &str, expected: &str| {
            self.vfs
                .read_to_string(&root.join(relative))
                .is_ok_and(|text| text == expected)
        };
        if !reads(PACKAGE_MANIFEST, bundle.manifest) {
            return false;
        }
        let checkout = bundle.sources.first().and_then(|source| {
            let depth = Path::new(source.relative_path).components().count();
            source.development_path.ancestors().nth(depth)
        });
        if checkout
            .and_then(|path| path.canonicalize().ok())
            .as_deref()
            == Some(root)
        {
            return true;
        }
        root.parent()
            .is_some_and(|parent| parent.ends_with("nieve/core"))
            && bundle
                .sources
                .iter()
                .all(|source| reads(source.relative_path, source.text))
    }
}

fn member_directories(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut members = Vec::new();
    for directory in [root.join("copos"), root.join("packages"), root.to_owned()] {
        if !directory.is_dir() {
            continue;
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && entry.path().join(PACKAGE_MANIFEST).is_file() {
                members.push(entry.path());
            }
        }
    }
    members.sort();
    Ok(members)
}
