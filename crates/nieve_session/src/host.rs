//! Host packages: declarations a host application provides under names it chooses.
//!
//! A host package is a set of ordinary `.nv` modules. Functions in them may leave out their
//! bodies, which means the host implements them. Every user package and detached file can import
//! a host package's modules by `name::module` without declaring a dependency; the bundled `nv`
//! package cannot. The host API is a high-durability input: replacing it re-runs only the
//! queries that read it.

use std::{
    collections::{BTreeMap, HashSet},
    fmt, io,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::Arc,
};

use nieve_analysis::db::{self, CallableKey, HostApi, HostPackage};
use nieve_base::VfsPath;
use salsa::{Cancelled, Durability, Setter};

use crate::{PackageData, Session, Snapshot, SourceFile};

/// A package the host provides: the name scripts import it by and the text of its modules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostPackageSource {
    /// The import name, such as `engine` in `engine::world`.
    pub name: String,
    /// The top-level `package` input can hold a matching `project::package` manifest.
    pub modules: Vec<HostModuleSource>,
}

/// One module of a host package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostModuleSource {
    /// The module path below the package, such as `world` or `world::entities`.
    pub path: String,
    pub text: Arc<str>,
}

impl HostPackageSource {
    /// Read every `.nv` file below `directory` as a host package named after the directory.
    /// A file's module path is its path below `directory` without the extension, with `::`
    /// between directories, so `world/entities.nv` is module `world::entities`.
    pub fn read_directory(directory: &Path) -> io::Result<Self> {
        let with_path = |error: io::Error| {
            io::Error::new(error.kind(), format!("{}: {error}", directory.display()))
        };
        let canonical = directory.canonicalize().map_err(with_path)?;
        let name = canonical
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                with_path(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a host package directory needs a UTF-8 name",
                ))
            })?
            .to_owned();
        let mut files = Vec::new();
        collect_sources(&canonical, &mut files)?;
        files.sort();
        let modules = files
            .into_iter()
            .map(|file| {
                let relative = file.strip_prefix(&canonical).expect("found below the root");
                let path = relative
                    .with_extension("")
                    .components()
                    .map(|component| component.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("::");
                let text = std::fs::read_to_string(&file).map_err(|error| {
                    io::Error::new(error.kind(), format!("{}: {error}", file.display()))
                })?;
                Ok(HostModuleSource {
                    path,
                    text: text.into(),
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { name, modules })
    }
}

fn collect_sources(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_sources(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "nv") {
            files.push(path);
        }
    }
    Ok(())
}

/// Why a host API was refused. The session keeps its previous host API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostApiError {
    /// A package name that is not an identifier.
    InvalidPackageName(String),
    /// `nv`, which names the bundled package.
    ReservedPackageName(String),
    /// Two packages with the same name.
    DuplicatePackage(String),
    /// A module path that is not `::`-separated identifiers.
    InvalidModulePath { package: String, module: String },
    /// Two modules of one package with the same path.
    DuplicateModule { package: String, module: String },
}

impl fmt::Display for HostApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPackageName(name) => {
                write!(formatter, "host package name `{name}` is not an identifier")
            }
            Self::ReservedPackageName(name) => write!(
                formatter,
                "host package name `{name}` is reserved for the bundled package"
            ),
            Self::DuplicatePackage(name) => {
                write!(formatter, "two host packages are named `{name}`")
            }
            Self::InvalidModulePath { package, module } => write!(
                formatter,
                "host package `{package}` has a module path `{module}` that is not identifiers separated by `::`"
            ),
            Self::DuplicateModule { package, module } => {
                write!(
                    formatter,
                    "host package `{package}` has two modules `{module}`"
                )
            }
        }
    }
}

impl std::error::Error for HostApiError {}

fn is_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

fn validate(packages: &[HostPackageSource]) -> Result<(), HostApiError> {
    let mut names = HashSet::new();
    for package in packages {
        if !is_identifier(&package.name) {
            return Err(HostApiError::InvalidPackageName(package.name.clone()));
        }
        if package.name == "nv" {
            return Err(HostApiError::ReservedPackageName(package.name.clone()));
        }
        if !names.insert(package.name.as_str()) {
            return Err(HostApiError::DuplicatePackage(package.name.clone()));
        }
        let mut modules = HashSet::new();
        for module in &package.modules {
            let error = || HostApiError::InvalidModulePath {
                package: package.name.clone(),
                module: module.path.clone(),
            };
            if !module.path.split("::").all(is_identifier) {
                return Err(error());
            }
            if !modules.insert(module.path.as_str()) {
                return Err(HostApiError::DuplicateModule {
                    package: package.name.clone(),
                    module: module.path.clone(),
                });
            }
        }
    }
    Ok(())
}

/// The in-memory path of a host module, such as `<host engine>/world/entities.nv`.
pub fn host_module_path(package: &str, module: &str) -> VfsPath {
    VfsPath::in_memory(format!(
        "<host {package}>/{}.nv",
        module.split("::").collect::<Vec<_>>().join("/")
    ))
}

impl Session {
    /// Replace the host API with `packages`. Unchanged packages and modules keep their inputs,
    /// so setting the same API again changes nothing. On error nothing changes.
    pub fn set_host_api(&mut self, packages: Vec<HostPackageSource>) -> Result<(), HostApiError> {
        validate(&packages)?;
        let mut inputs = BTreeMap::new();
        for package in packages {
            let mut modules = Vec::new();
            for module in package.modules {
                let path = host_module_path(&package.name, &module.path);
                let file = match self.files.get(&path) {
                    Some(&file) => {
                        if *file.text(&self.db) != module.text {
                            file.set_parsed_text(&mut self.db, module.text);
                        }
                        file
                    }
                    None => {
                        let file = SourceFile::parsed(
                            &self.db,
                            path.clone(),
                            module.text,
                            Durability::HIGH,
                        );
                        self.files.insert(path, file);
                        file
                    }
                };
                modules.push((module.path, file));
            }
            modules.sort_by(|left, right| left.0.cmp(&right.0));
            let input = match self.host_packages.get(&package.name) {
                Some(&input) => {
                    if *input.modules(&self.db) != modules {
                        input
                            .set_modules(&mut self.db)
                            .with_durability(Durability::HIGH)
                            .to(modules);
                    }
                    input
                }
                None => HostPackage::builder(package.name.clone(), modules)
                    .durability(Durability::HIGH)
                    .new(&self.db),
            };
            inputs.insert(package.name, input);
        }
        let removed: Vec<_> = self
            .host_packages
            .iter()
            .filter(|(name, _)| !inputs.contains_key(*name))
            .flat_map(|(_, input)| input.modules(&self.db).iter().map(|(_, file)| *file))
            .collect();
        self.files.retain(|_, file| !removed.contains(file));
        let list: Vec<_> = inputs.values().copied().collect();
        let api = HostApi::get(&self.db);
        if *api.packages(&self.db) != list {
            api.set_packages(&mut self.db)
                .with_durability(Durability::HIGH)
                .to(list);
        }
        self.host_packages = inputs.into_iter().collect();
        Ok(())
    }
}

impl Snapshot {
    /// The host functions that the callables declared in `file` can reach when `file` is
    /// analyzed within `package`, sorted by key. A callable reaches every function it names,
    /// called or used as a value, directly or through other callables. Empty if that analysis
    /// does not read `file`.
    pub fn host_calls(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Vec<CallableKey>, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(|| {
            let inputs = &db::package_inputs(&self.db, package).files;
            let Some(index) = inputs.iter().position(|&input| input == file) else {
                return Vec::new();
            };
            db::package_modules(&self.db, package)
                .get(index)
                .map(|&module| db::module_host_calls(&self.db, module).clone())
                .unwrap_or_default()
        }))
    }
}
