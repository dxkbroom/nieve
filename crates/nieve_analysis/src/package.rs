use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A package identified by a `package.nv` file and conventional source roots.
pub struct Package {
    root: PathBuf,
}

impl Package {
    pub fn at(root: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(root.join("package.nv")) {
            Ok(metadata) if metadata.is_file() => Ok(Some(Self {
                root: root.to_owned(),
            })),
            Ok(_) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn discover(directory: &Path) -> io::Result<Option<Self>> {
        for ancestor in directory.ancestors() {
            if let Some(package) = Self::at(ancestor)? {
                return Ok(Some(package));
            }
        }
        Ok(None)
    }

    #[cfg(test)]
    pub(crate) fn name_at(root: &Path) -> String {
        let manifest = fs::read_to_string(root.join("package.nv")).unwrap_or_default();
        name_from_manifest(root, &manifest)
    }

    pub fn source_root(&self) -> PathBuf {
        self.root.join("src")
    }

    fn test_root(&self) -> PathBuf {
        self.root.join("test")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn for_source_directory(directory: &Path) -> io::Result<Option<Self>> {
        let directory = absolute_directory(directory)?;
        Ok(Self::discover(&directory)?
            .filter(|package| package.contains_source_directory(&directory)))
    }

    fn contains_source_directory(&self, directory: &Path) -> bool {
        directory.starts_with(self.source_root()) || directory.starts_with(self.test_root())
    }

    pub fn source_files(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for directory in self.source_directories()? {
            paths.extend(crate::source_files_in_directory(&directory)?);
        }
        paths.sort();
        Ok(paths)
    }

    /// Source files from this package and its declared workspace dependencies, for tests that
    /// analyze packages by path.
    #[cfg(test)]
    pub(crate) fn analysis_source_files(&self) -> io::Result<Vec<PathBuf>> {
        let root = self.root.canonicalize()?;
        let mut pending = vec![root.clone()];
        let mut seen = std::collections::BTreeSet::new();
        let mut files = std::collections::BTreeSet::new();
        while let Some(root) = pending.pop() {
            if !seen.insert(root.clone()) {
                continue;
            }
            let package = Self { root: root.clone() };
            files.extend(package.source_files()?);
            if let Some(workspace) = root
                .ancestors()
                .find(|dir| dir.join("workspace.nv").is_file())
            {
                let manifest = fs::read_to_string(root.join("package.nv"))?;
                for name in workspace_dependencies(&manifest) {
                    let candidates = [workspace.join("packages"), workspace.to_owned()];
                    let mut dependency = None;
                    for directory in candidates.into_iter().filter(|dir| dir.is_dir()) {
                        for entry in fs::read_dir(directory)? {
                            let entry = entry?;
                            let path = entry.path();
                            if entry.file_type()?.is_dir()
                                && Self::at(&path)?.is_some()
                                && Self::name_at(&path) == name
                            {
                                dependency = Some(path);
                                break;
                            }
                        }
                        if dependency.is_some() {
                            break;
                        }
                    }
                    if let Some(path) = dependency {
                        pending.push(path);
                    }
                }
            }
        }
        Ok(files.into_iter().collect())
    }

    /// Find source directories under `src/` and, when present, `test/`.
    fn source_directories(&self) -> io::Result<Vec<PathBuf>> {
        let source = self.source_root();
        check_root(&source, false)?;
        let mut pending = vec![source];
        let test = self.test_root();
        if check_root(&test, true)? {
            pending.push(test);
        }
        let mut directories = Vec::new();
        while let Some(directory) = pending.pop() {
            if Self::at(&directory)?.is_some() {
                continue;
            }
            for entry in fs::read_dir(&directory)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    pending.push(entry.path());
                }
            }
            directories.push(directory);
        }
        directories.sort();
        Ok(directories)
    }
}

/// The package name a manifest declares, falling back to the root directory name.
pub(crate) fn name_from_manifest(root: &Path, manifest: &str) -> String {
    if let Ok(parsed) = crate::parse(manifest)
        && let Some((_, name)) = parsed
            .project_directives(manifest)
            .find(|(directive, _)| *directive == "package")
    {
        return name;
    }
    // Preserve name discovery for manifests using the proposed extra fields.
    if let Some(name) = manifest
        .lines()
        .filter_map(|line| line.trim().strip_prefix("#![project::package("))
        .map(|line| line.split([',', ')']).next().unwrap_or_default().trim())
        .find(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    root.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("package")
        .to_owned()
}

/// Read the `package.nv` manifest of every package that owns one of `paths`.
///
/// The package that owns `source_root` is always included when it has a manifest.
#[cfg(test)]
pub(crate) fn read_manifests(
    paths: &[PathBuf],
    source_root: &Path,
) -> crate::semantic::PackageManifests {
    let mut manifests = crate::semantic::PackageManifests::new();
    let roots = paths
        .iter()
        .flat_map(|path| path.ancestors().skip(1))
        .chain(source_root.parent());
    for root in roots {
        if manifests.contains_key(root) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(root.join("package.nv")) {
            manifests.insert(root.to_owned(), text);
        }
    }
    manifests
}

#[cfg(test)]
pub(crate) fn workspace_dependencies(manifest: &str) -> Vec<String> {
    crate::parse(manifest).map_or_else(
        |_| Vec::new(),
        |parsed| {
            parsed
                .project_directives(manifest)
                .filter_map(|(directive, name)| (directive == "dependency").then_some(name))
                .collect()
        },
    )
}

fn check_root(path: &Path, optional: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected a directory at {}", path.display()),
        )),
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
    }
}

/// A package limits its source files to the source and test roots.
pub fn is_source_directory(directory: &Path) -> io::Result<bool> {
    let directory = absolute_directory(directory)?;
    Ok(Package::discover(&directory)?
        .is_none_or(|package| package.contains_source_directory(&directory)))
}

fn absolute_directory(directory: &Path) -> io::Result<PathBuf> {
    match directory.canonicalize() {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => std::path::absolute(directory),
        Err(error) => Err(error),
    }
}
