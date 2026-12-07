use std::ops::Range;

use crate::Diagnostic;

use super::{
    model::{Reference, SemanticModel, SymbolKind},
    module::{Modules, path_name},
    operations::Operations,
    resolve::Families,
};

pub(super) fn resolve_imports(
    modules: &Modules,
    files: &[super::source_text::Input<'_>],
    functions: &[super::model::FunctionInfo],
    families: &mut [Families],
    names: &mut [Families],
    models: &mut [SemanticModel],
    operations: &mut Operations,
) {
    let exports: Vec<Families> = families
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
                                functions[index].public && functions[index].owner.is_none()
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
                model.diagnostics.push(modules.unresolved_import(
                    file,
                    &path,
                    import.module.clone(),
                ));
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
                    names[file].contains_key(&member.text),
                ) {
                    continue;
                }
                let Some(exported) = exports[target].get(&member.text) else {
                    let mut attributes = files[target]
                        .0
                        .attributes
                        .iter()
                        .filter(|attribute| attribute.name.text == member.text);
                    if attributes.any(|attribute| attribute.public || file == target) {
                        continue;
                    }
                    if files[target]
                        .0
                        .attributes
                        .iter()
                        .any(|attribute| attribute.name.text == member.text)
                    {
                        report(
                            model,
                            "nv::semantic::private_member",
                            format!("member `{}` in module `{path}` is private", member.text),
                            member.span.clone(),
                        );
                        continue;
                    }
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
                if names[file].contains_key(&member.text) {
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
                        target: functions[*declaration].definition,
                        kind: SymbolKind::Function,
                    });
                }
                families[file].insert(member.text, exported.clone());
                names[file].insert(member.text, exported.clone());
            }
        }
    }
}

fn report(model: &mut SemanticModel, code: &'static str, message: String, span: Range<usize>) {
    model.diagnostics.push(Diagnostic {
        code,
        message,
        span,
    });
}

#[cfg(test)]
mod tests {
    use crate::test_support::Analyzed;

    fn codes(analyzed: &Analyzed, file: &str) -> Vec<&'static str> {
        analyzed
            .analysis()
            .diagnostics(analyzed.file(file))
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    }

    #[test]
    fn imports_are_file_scoped_and_require_public_members() {
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                (
                    "/app/src/main.nv",
                    "#![scope::import(tools::names, members: [open, hidden, missing, clash])]
#![scope::import(missing, members: [open])]
function main() -> Int { open(1) }
function clash() -> Int { 0 }
function other() -> Int { unselected() }",
                ),
                ("/app/src/sibling.nv", "function main() -> Int { open(1) }"),
                (
                    "/app/src/tools/names.nv",
                    "pub function open(_ value: Int) -> Int { value }
function hidden() -> Int { 0 }
pub function clash() -> Int { 0 }
pub function unselected() -> Int { 0 }",
                ),
            ],
            "/app",
        );
        assert_eq!(
            codes(&analyzed, "src/main.nv"),
            [
                "nv::semantic::private_member",
                "nv::semantic::unknown_member",
                "nv::semantic::import_conflict",
                "nv::semantic::unknown_module",
                "nv::semantic::unknown_function",
            ]
        );
        assert_eq!(
            codes(&analyzed, "src/sibling.nv"),
            ["nv::semantic::unknown_function"]
        );
        assert!(codes(&analyzed, "tools/names.nv").is_empty());
    }

    #[test]
    fn resolves_workspace_dependencies_from_in_memory_manifests() {
        let app = "#![scope::import(shapes::area, members: [square])]

function main() -> Int { square(3) }";
        let area = "pub function square(_ side: Int) -> Int { side * side }";
        // None of these paths exist: every package fact comes from the manifests.
        let codes = |app_manifest: &str| {
            let analyzed = Analyzed::package(
                &[
                    ("/workspace/workspace.nv", ""),
                    ("/workspace/packages/app/package.nv", app_manifest),
                    ("/workspace/packages/app/src/main.nv", app),
                    (
                        "/workspace/packages/shapes/package.nv",
                        "#![project::package(shapes)]",
                    ),
                    ("/workspace/packages/shapes/src/area.nv", area),
                ],
                "/workspace/packages/app",
            );
            codes(&analyzed, "app/src/main.nv")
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
