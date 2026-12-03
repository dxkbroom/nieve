use std::ops::Range;

use crate::{
    Diagnostic,
    ast::{Function, SourceFile},
};

use super::{
    model::{DeclarationId, Reference, SemanticModel, SymbolKind},
    module::{Modules, path_name},
    operations::Operations,
    resolve::Families,
};

pub(super) fn resolve_imports<'a>(
    modules: &Modules,
    files: &[(&SourceFile<'a>, &'a str)],
    declarations: &[(usize, &Function<'a>, Option<usize>)],
    families: &mut [Families<'a>],
    names: &mut [Families<'a>],
    models: &mut [SemanticModel<'a>],
    operations: &mut Operations<'a>,
) {
    let exports: Vec<Families<'a>> = families
        .iter()
        .map(|families| {
            families
                .iter()
                .map(|(&name, indices)| {
                    (
                        name,
                        indices
                            .iter()
                            .copied()
                            .filter(|&index| {
                                declarations[index].1.public && declarations[index].2.is_none()
                            })
                            .collect(),
                    )
                })
                .collect()
        })
        .collect();
    for (file, (ast, _)) in files.iter().enumerate() {
        let model = &mut models[file];
        let mut aliases = std::collections::HashSet::new();
        for import in &ast.imports {
            if import.types {
                continue;
            }
            let path = path_name(&import.path);
            let Some(target) = modules.resolve(file, &path) else {
                if modules.names[file].is_none() {
                    report(
                        model,
                        "nv::semantic::import_outside_package",
                        "module imports require a package".into(),
                        import.span.clone(),
                    );
                } else {
                    report(
                        model,
                        "nv::semantic::unknown_module",
                        format!("unknown module `{path}`"),
                        import.module.clone(),
                    );
                }
                continue;
            };
            if let Some(alias) = &import.alias {
                if !aliases.insert(alias.text) {
                    report(
                        model,
                        "nv::semantic::import_conflict",
                        format!("module alias `{}` is already in scope", alias.text),
                        alias.span.clone(),
                    );
                }
                continue;
            }
            for member in &import.members {
                if operations.operation_import(
                    file,
                    target,
                    member,
                    model,
                    names[file].contains_key(member.text),
                ) {
                    continue;
                }
                let Some(exported) = exports[target].get(member.text) else {
                    report(
                        model,
                        "nv::semantic::unknown_member",
                        format!("module `{path}` has no member `{}`", member.text),
                        member.span.clone(),
                    );
                    continue;
                };
                if exported.is_empty() {
                    report(
                        model,
                        "nv::semantic::private_member",
                        format!("member `{}` in module `{path}` is private", member.text),
                        member.span.clone(),
                    );
                    continue;
                }
                if names[file].contains_key(member.text) {
                    report(
                        model,
                        "nv::semantic::import_conflict",
                        format!("name `{}` is already in scope", member.text),
                        member.span.clone(),
                    );
                    continue;
                }
                if let [declaration] = exported.as_slice() {
                    model.references.push(Reference {
                        span: member.span.clone(),
                        target: DeclarationId::Function(*declaration),
                        kind: SymbolKind::Function,
                    });
                }
                families[file].insert(member.text, exported.clone());
                names[file].insert(member.text, exported.clone());
            }
        }
    }
}

fn report(model: &mut SemanticModel<'_>, code: &'static str, message: String, span: Range<usize>) {
    model.diagnostics.push(Diagnostic {
        code,
        message,
        span,
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::{analyze_package, parse};

    #[test]
    fn imports_are_file_scoped_and_require_public_members() {
        let sources = [
            (
                "src/main.nv",
                "#![scope::import(tools::names, members: [open, hidden, missing, clash])]
#![scope::import(missing, members: [open])]
function main() -> Int { open(1) }
function clash() -> Int { 0 }
function other() -> Int { unselected() }",
            ),
            ("src/sibling.nv", "function main() -> Int { open(1) }"),
            (
                "src/tools/names.nv",
                "pub function open(_ value: Int) -> Int { value }
function hidden() -> Int { 0 }
pub function clash() -> Int { 0 }
pub function unselected() -> Int { 0 }",
            ),
        ];
        let parsed: Vec<_> = sources
            .iter()
            .map(|(_, text)| parse(text).unwrap())
            .collect();
        let inputs: Vec<_> = parsed
            .iter()
            .zip(sources)
            .map(|(parsed, (_, text))| (parsed, text))
            .collect();
        let analysis = analyze_package(
            &inputs,
            sources.iter().map(|(path, _)| (*path).into()).collect(),
            Path::new("src"),
        );
        let codes = |file| {
            analysis
                .diagnostics(file)
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            codes(crate::FileId::new(0)),
            [
                "nv::semantic::private_member",
                "nv::semantic::unknown_member",
                "nv::semantic::import_conflict",
                "nv::semantic::unknown_module",
                "nv::semantic::unknown_function",
            ]
        );
        assert_eq!(
            codes(crate::FileId::new(1)),
            ["nv::semantic::unknown_function"]
        );
        assert!(codes(crate::FileId::new(2)).is_empty());
    }

    #[test]
    fn resolves_workspace_dependencies_from_in_memory_manifests() {
        let app = "#![scope::import(shapes::area, members: [square])]

function main() -> Int { square(3) }";
        let area = "pub function square(_ side: Int) -> Int { side * side }";
        let parsed = [parse(app).unwrap(), parse(area).unwrap()];
        let inputs = [(&parsed[0], app), (&parsed[1], area)];
        // None of these paths exist: every package fact comes from the manifests below.
        let workspace = Path::new("/nieve-in-memory/workspace/packages");
        let paths = vec![
            workspace.join("app/src/main.nv"),
            workspace.join("shapes/src/area.nv"),
        ];
        let codes = |app_manifest: &str| {
            let manifests = crate::PackageManifests::from([
                (workspace.join("app"), app_manifest.to_owned()),
                (
                    workspace.join("shapes"),
                    "#![project::package(shapes)]".to_owned(),
                ),
            ]);
            let analysis = crate::analyze_package_with_manifests(
                &inputs,
                paths.clone(),
                &workspace.join("app/src"),
                manifests,
            );
            analysis
                .diagnostics(crate::FileId::new(0))
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>()
        };

        assert!(
            codes(
                "#![project::package(app)]
#![project::dependency(shapes, source: workspace())]"
            )
            .is_empty()
        );
        let undeclared = codes("#![project::package(app)]");
        assert!(
            undeclared.contains(&"nv::semantic::unknown_module"),
            "{undeclared:?}"
        );
    }
}
