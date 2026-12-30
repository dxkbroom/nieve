//! The package graph as queries: manifests, workspace membership, dependency edges and the
//! files each analysis sees.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::Path,
    sync::Arc,
};

use super::{Db, HostApi, PackageData, PackageKind, SessionConfig, SourceFile, WorkspaceData};
use crate::{Code, Diagnostic, ModuleOrigin, PackageOrigin};
use nieve_syntax::{ProjectAnnotation, ProjectPermission};

/// What a `copo.nv` declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The declared name, or the root directory name when the manifest declares none.
    pub name: String,
    /// The span of the declared name, if any.
    pub name_span: Option<Range<usize>>,
    pub dependencies: Vec<Dependency>,
    /// Permissions requested by the manifest. Trust is established by the session.
    pub requested_permissions: Vec<ProjectPermission>,
    annotation_diagnostics: Vec<Diagnostic>,
}

/// A `#![project::dependency(name, source: workspace())]` directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub span: Range<usize>,
}

/// A diagnostic in a manifest file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectDiagnostic {
    pub file: SourceFile,
    pub diagnostic: Diagnostic,
}

/// Parse a package manifest into its name and dependencies.
#[salsa::tracked(returns(ref))]
pub fn package_manifest(db: &dyn Db, package: PackageData) -> Manifest {
    let root_name = || {
        package
            .root(db)
            .as_path()
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("copo")
            .to_owned()
    };
    let Some(file) = package.manifest(db) else {
        return Manifest {
            name: root_name(),
            name_span: None,
            dependencies: Vec::new(),
            requested_permissions: Vec::new(),
            annotation_diagnostics: Vec::new(),
        };
    };
    let text = file.text(db);
    let parsed = file.parse(db).source();
    let mut name = None;
    let mut dependencies = Vec::new();
    let mut requested_permissions = Vec::new();
    for annotation in parsed.project_annotations(text) {
        match annotation {
            ProjectAnnotation::Copo {
                name: argument,
                span,
                permissions,
            } if name.is_none() => {
                name = Some((argument, span));
                requested_permissions = permissions;
            }
            ProjectAnnotation::WorkspaceDependency { name, span } => {
                dependencies.push(Dependency { name, span })
            }
            _ => {}
        }
    }
    let (name, name_span) =
        name.map_or_else(|| (root_name(), None), |(name, span)| (name, Some(span)));
    Manifest {
        name,
        name_span,
        dependencies,
        requested_permissions,
        annotation_diagnostics: parsed.project_annotation_diagnostics(text),
    }
}

/// The packages of a workspace, sorted by root and without duplicates.
#[salsa::tracked(returns(ref))]
pub fn workspace_packages(db: &dyn Db, workspace: WorkspaceData) -> Vec<PackageData> {
    let mut members = workspace.members(db).clone();
    members.sort_by(|left, right| left.root(db).cmp(right.root(db)));
    members.dedup();
    members
}

/// Resolved dependency edges between the loaded packages, and manifest diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageGraph {
    core: PackageData,
    edges: HashMap<PackageData, Vec<PackageData>>,
    diagnostics: Vec<ProjectDiagnostic>,
}

impl PackageGraph {
    /// The direct dependencies of `package`. Every package except `nv` depends on `nv`, which
    /// comes last.
    pub fn dependencies(&self, package: PackageData) -> Vec<PackageData> {
        let mut dependencies = self.edges.get(&package).cloned().unwrap_or_default();
        if package != self.core {
            dependencies.push(self.core);
        }
        dependencies
    }

    /// `package` and every package it depends on, directly or not, except `nv`.
    pub fn closure(&self, package: PackageData) -> Vec<PackageData> {
        let mut seen = HashSet::from([package]);
        let mut order = vec![package];
        let mut next = 0;
        while let Some(&current) = order.get(next) {
            next += 1;
            for &dependency in self.edges.get(&current).into_iter().flatten() {
                if seen.insert(dependency) {
                    order.push(dependency);
                }
            }
        }
        order
    }

    /// Manifest and workspace errors, sorted by file and position.
    pub fn diagnostics(&self) -> &[ProjectDiagnostic] {
        &self.diagnostics
    }
}

/// Resolve every loaded package's dependencies among the members of its workspaces, and report
/// manifest and workspace errors.
#[salsa::tracked(returns(ref))]
pub fn package_graph(db: &dyn Db, config: SessionConfig) -> PackageGraph {
    let core = config.core(db);
    let workspaces = config.workspaces(db);
    let mut packages = config.packages(db).clone();
    for &workspace in workspaces {
        packages.extend(workspace_packages(db, workspace));
    }
    packages.sort_by(|left, right| left.root(db).cmp(right.root(db)));
    packages.dedup();

    let mut diagnostics = Vec::new();
    let mut report = |file: Option<SourceFile>, diagnostic: Diagnostic| {
        if let Some(file) = file {
            diagnostics.push(ProjectDiagnostic { file, diagnostic });
        }
    };

    let mut edges = HashMap::new();
    let mut edge_spans = HashMap::new();
    for &package in &packages {
        if package.kind(db) != PackageKind::User {
            continue;
        }
        let manifest = package_manifest(db, package);
        for diagnostic in &manifest.annotation_diagnostics {
            report(package.manifest(db), diagnostic.clone());
        }
        if manifest.name == "nv" {
            report(
                package.manifest(db),
                Code::ProjectReservedPackageName.diagnostic(
                    "the copo name `nv` is reserved for the bundled copo".to_owned(),
                    manifest.name_span.clone().unwrap_or(0..0),
                ),
            );
        }
        if HostApi::for_package(db, package)
            .iter()
            .any(|host| *host.name(db) == manifest.name)
        {
            report(
                package.manifest(db),
                Code::ProjectReservedPackageName.diagnostic(
                    format!(
                        "the copo name `{}` is taken by a copo the host provides",
                        manifest.name
                    ),
                    manifest.name_span.clone().unwrap_or(0..0),
                ),
            );
        }
        let mut containing: Vec<_> = workspaces
            .iter()
            .copied()
            .filter(|&workspace| workspace_packages(db, workspace).contains(&package))
            .collect();
        // The nearest workspace wins when a name exists in several.
        containing.sort_by_key(|workspace| {
            std::cmp::Reverse(workspace.root(db).as_path().as_os_str().len())
        });
        let mut resolved = Vec::new();
        for dependency in &manifest.dependencies {
            let target = containing.iter().find_map(|&workspace| {
                workspace_packages(db, workspace)
                    .iter()
                    .copied()
                    .find(|&member| {
                        member != package
                            && member.kind(db) == PackageKind::User
                            && package_manifest(db, member).name == dependency.name
                    })
            });
            match target {
                Some(target) => {
                    if !resolved.contains(&target) {
                        resolved.push(target);
                        edge_spans.insert((package, target), dependency.span.clone());
                    }
                }
                None => {
                    let message = if containing.is_empty() {
                        format!(
                            "`{}` cannot be resolved: `source: workspace()` needs this copo to be in a workspace",
                            dependency.name
                        )
                    } else {
                        format!(
                            "no copo named `{}` in this copo's workspace",
                            dependency.name
                        )
                    };
                    report(
                        package.manifest(db),
                        Code::ProjectUnknownDependency.diagnostic(message, dependency.span.clone()),
                    );
                }
            }
        }
        edges.insert(package, resolved);
    }

    for cycle in cycles(&packages, &edges) {
        let names: Vec<_> = cycle
            .iter()
            .chain(cycle.first())
            .map(|&package| package_manifest(db, package).name.as_str())
            .collect();
        let message = format!("dependency cycle: {}", names.join(" -> "));
        for (index, &package) in cycle.iter().enumerate() {
            let next = cycle[(index + 1) % cycle.len()];
            report(
                package.manifest(db),
                Code::ProjectDependencyCycle.diagnostic(
                    message.clone(),
                    edge_spans.get(&(package, next)).cloned().unwrap_or(0..0),
                ),
            );
        }
    }

    for &workspace in workspaces {
        let mut by_name: HashMap<&str, Vec<PackageData>> = HashMap::new();
        for &member in workspace_packages(db, workspace) {
            if member.kind(db) == PackageKind::User {
                by_name
                    .entry(package_manifest(db, member).name.as_str())
                    .or_default()
                    .push(member);
            }
        }
        for (name, members) in by_name {
            if members.len() < 2 {
                continue;
            }
            for &member in &members {
                let others: Vec<_> = members
                    .iter()
                    .filter(|&&other| other != member)
                    .map(|other| other.root(db).as_path().display().to_string())
                    .collect();
                report(
                    member.manifest(db),
                    Code::ProjectDuplicatePackageName.diagnostic(
                        format!(
                            "another copo in this workspace is also named `{name}`: {}",
                            others.join(", ")
                        ),
                        package_manifest(db, member)
                            .name_span
                            .clone()
                            .unwrap_or(0..0),
                    ),
                );
            }
        }
    }

    for &inner in workspaces {
        let root = inner.root(db).as_path();
        if let Some(outer) = workspaces.iter().find(|outer| {
            let outer = outer.root(db).as_path();
            outer != root && root.starts_with(outer)
        }) {
            report(
                inner.manifest(db),
                Code::ProjectNestedWorkspace.diagnostic(
                    format!(
                        "workspaces cannot nest: this workspace is inside the workspace at {}",
                        outer.root(db).as_path().display()
                    ),
                    0..0,
                ),
            );
        }
        for &member in workspace_packages(db, inner) {
            if !member.root(db).as_path().starts_with(root) {
                report(
                    member.manifest(db).or(inner.manifest(db)),
                    Code::ProjectPackageOutsideWorkspace.diagnostic(
                        format!(
                            "copo `{}` must be inside its workspace at {}",
                            package_manifest(db, member).name,
                            root.display()
                        ),
                        0..0,
                    ),
                );
            }
        }
    }

    diagnostics.sort_by(|left, right| {
        (
            left.file.path(db),
            left.diagnostic.span.start,
            left.diagnostic.code,
        )
            .cmp(&(
                right.file.path(db),
                right.diagnostic.span.start,
                right.diagnostic.code,
            ))
    });
    diagnostics.dedup();
    PackageGraph {
        core,
        edges,
        diagnostics,
    }
}

/// Every elementary dependency cycle, each listed once, starting at its smallest package.
fn cycles(
    packages: &[PackageData],
    edges: &HashMap<PackageData, Vec<PackageData>>,
) -> Vec<Vec<PackageData>> {
    fn visit(
        package: PackageData,
        edges: &HashMap<PackageData, Vec<PackageData>>,
        stack: &mut Vec<PackageData>,
        done: &mut HashSet<PackageData>,
        found: &mut Vec<Vec<PackageData>>,
    ) {
        if let Some(start) = stack.iter().position(|&entry| entry == package) {
            found.push(stack[start..].to_vec());
            return;
        }
        if done.contains(&package) {
            return;
        }
        stack.push(package);
        for &dependency in edges.get(&package).into_iter().flatten() {
            visit(dependency, edges, stack, done, found);
        }
        stack.pop();
        done.insert(package);
    }
    let mut found = Vec::new();
    let mut done = HashSet::new();
    for &package in packages {
        visit(package, edges, &mut Vec::new(), &mut done, &mut found);
    }
    found
}

/// The files one analysis reads, in order, with the package and module each belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInputs {
    pub files: Vec<SourceFile>,
    pub origins: Vec<ModuleOrigin>,
    pub(crate) core_permissions: Vec<ProjectPermission>,
    pub(crate) host_permissions: HashMap<Arc<str>, Vec<ProjectPermission>>,
}

/// The files of `package` and of everything it depends on, sorted by path, followed by the
/// modules of the host copos (except for the bundled package) and the bundled `nv` modules.
#[salsa::tracked(returns(ref))]
pub fn package_inputs(db: &dyn Db, package: PackageData) -> PackageInputs {
    let config = SessionConfig::get(db);
    let core = config.core(db);
    let mut files = Vec::new();
    if package.kind(db) == PackageKind::BundledCopy {
        return bundled_copy_inputs(db, package, core);
    }
    if package.kind(db) == PackageKind::Detached {
        files.extend(
            package
                .files(db)
                .iter()
                .map(|&file| (file, ModuleOrigin::Detached)),
        );
    } else {
        for member in package_graph(db, config).closure(package) {
            if member == core {
                continue;
            }
            let manifest = package_manifest(db, member);
            let root = member.root(db).as_path();
            // When editing a shipped host copo, check its own files as host
            // declarations. Never inherit compiler permissions from this path.
            if member == package
                && nieve_core_lib::HOST_ROOTS
                    .iter()
                    .any(|&(name, path)| manifest.name == name && root == Path::new(path))
            {
                let name: Arc<str> = manifest.name.as_str().into();
                for &file in member.files(db) {
                    files.push((
                        file,
                        ModuleOrigin::Host {
                            package: name.clone(),
                            module: module_path(root, file.path(db).as_path()),
                        },
                    ));
                }
                continue;
            }
            let origin = Arc::new(PackageOrigin {
                root: root.to_owned(),
                name: manifest.name.clone(),
                dependencies: manifest
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.name.clone())
                    .collect(),
            });
            for &file in member.files(db) {
                files.push((
                    file,
                    ModuleOrigin::Package {
                        package: origin.clone(),
                        module: module_path(root, file.path(db).as_path()),
                    },
                ));
            }
        }
        files.sort_by(|(left, _), (right, _)| left.path(db).cmp(right.path(db)));
        files.dedup_by(|(left, _), (right, _)| left == right);
    }
    let mut host_permissions = HashMap::new();
    if package != core {
        for &host in HostApi::for_package(db, package) {
            let name: Arc<str> = host.name(db).as_str().into();
            let modules = host.modules(db);
            let manifest = modules
                .iter()
                .find(|(module, _)| module == "copo")
                .and_then(|(_, file)| {
                    host_manifest_permissions(db, *file, &name)
                        .map(|permissions| (*file, permissions))
                });
            let manifest_file = manifest.as_ref().map(|(file, _)| *file);
            if let Some((_, permissions)) = manifest {
                host_permissions.insert(name.clone(), permissions);
            }
            files.extend(
                modules
                    .iter()
                    .filter(|(_, file)| Some(*file) != manifest_file)
                    .map(|(module, file)| {
                        (
                            *file,
                            ModuleOrigin::Host {
                                package: name.clone(),
                                module: module.clone(),
                            },
                        )
                    }),
            );
        }
    }
    files.extend(
        core.files(db)
            .iter()
            .enumerate()
            .map(|(module, &file)| (file, ModuleOrigin::Bundled(module))),
    );
    let (files, origins) = files.into_iter().unzip();
    PackageInputs {
        files,
        origins,
        core_permissions: package_manifest(db, core).requested_permissions.clone(),
        host_permissions,
    }
}

/// The inputs of an on-disk copy of the bundled package: the bundled modules in their usual
/// order, each taken from the copy when it has a file at the module's relative path and from the
/// compiled-in sources otherwise. Files of the copy that are not bundled modules are not read,
/// because this binary has no module of that name. Like the bundled package itself, the copy
/// sees no host copos and gets the permissions of the bundled manifest, not of its own.
fn bundled_copy_inputs(db: &dyn Db, package: PackageData, core: PackageData) -> PackageInputs {
    let root = package.root(db).as_path();
    let own: HashMap<_, _> = package
        .files(db)
        .iter()
        .filter_map(|&file| {
            let relative = file.path(db).as_path().strip_prefix(root).ok()?;
            Some((relative.to_owned(), file))
        })
        .collect();
    let (files, origins) = core
        .files(db)
        .iter()
        .zip(nieve_core_lib::RELATIVE_PATHS)
        .enumerate()
        .map(|(module, (&compiled, relative))| {
            let file = own.get(Path::new(relative)).copied().unwrap_or(compiled);
            (file, ModuleOrigin::Bundled(module))
        })
        .unzip();
    PackageInputs {
        files,
        origins,
        core_permissions: package_manifest(db, core).requested_permissions.clone(),
        host_permissions: HashMap::new(),
    }
}

/// Only the manifest of an explicitly registered host copo may authorize its modules.
fn host_manifest_permissions(
    db: &dyn Db,
    file: SourceFile,
    expected_name: &str,
) -> Option<Vec<ProjectPermission>> {
    let text = file.text(db);
    let parsed = file.parse(db).source();
    if !parsed.syntax_diagnostics().is_empty()
        || !parsed.project_annotation_diagnostics(text).is_empty()
    {
        return None;
    }
    let mut packages = parsed
        .project_annotations(text)
        .filter_map(|annotation| match annotation {
            ProjectAnnotation::Copo {
                name, permissions, ..
            } => Some((name, permissions)),
            _ => None,
        });
    let (name, permissions) = packages.next()?;
    (name == expected_name && packages.next().is_none()).then_some(permissions)
}

fn module_path(root: &Path, path: &Path) -> String {
    let relative = path
        .strip_prefix(root.join("src"))
        .or_else(|_| path.strip_prefix(root.join("test")))
        .unwrap_or(path);
    crate::semantic::module_path(relative)
}
