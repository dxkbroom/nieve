//! Package and workspace discovery on disk. This is the only part of the session that lists
//! directories; file text still goes through the [`Vfs`](crate::Vfs).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use nieve_analysis::Package;
use nieve_base::VfsPath;

use crate::{PackageData, PackageKind, Session, WorkspaceData};

const PACKAGE_MANIFEST: &str = "package.nv";
const WORKSPACE_MANIFEST: &str = "workspace.nv";

impl Session {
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

    /// Load the workspace at `root` with its member packages: directories under `packages/` or
    /// directly under the root that contain a `package.nv`. A workspace inside another workspace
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
        Ok(self.set_package(root.clone(), PackageKind::User, Some(manifest), files))
    }
}

fn member_directories(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut members = Vec::new();
    for directory in [root.join("packages"), root.to_owned()] {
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
