use std::{collections::HashMap, ops::Range, path::Path};

use crate::{
    Diagnostic,
    ast::{Function, SourceFile},
};

use super::{
    model::{DeclarationId, Reference, SemanticModel, SymbolKind},
    module::PackageLayout,
    resolve::Families,
};

pub(super) fn resolve_imports<'a>(
    layout: Option<&PackageLayout>,
    files: &[(&SourceFile<'a>, &'a str)],
    declarations: &[(usize, &Function<'a>, Option<usize>)],
    families: &mut [Families<'a>],
    names: &mut [Families<'a>],
    models: &mut [SemanticModel<'a>],
) {
    let paths: HashMap<&Path, usize> = layout
        .iter()
        .flat_map(|layout| {
            layout
                .paths
                .iter()
                .enumerate()
                .map(|(index, path)| (path.as_path(), index))
        })
        .collect();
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
        for import in &ast.imports {
            if import.types {
                continue;
            }
            let Some(layout) = layout else {
                report(
                    model,
                    "nv::semantic::import_outside_package",
                    "module imports require a package".to_owned(),
                    import.span.clone(),
                );
                continue;
            };
            let mut target_path = layout.source_root.clone();
            for component in &import.path {
                target_path.push(component.text);
            }
            target_path.set_extension("nv");
            let path = import
                .path
                .iter()
                .map(|part| part.text)
                .collect::<Vec<_>>()
                .join("::");
            let Some(&target) = paths.get(target_path.as_path()) else {
                report(
                    model,
                    "nv::semantic::unknown_module",
                    format!("unknown module `{path}`"),
                    import.module.clone(),
                );
                continue;
            };
            for member in &import.members {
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
            codes(0),
            [
                "nv::semantic::private_member",
                "nv::semantic::unknown_member",
                "nv::semantic::import_conflict",
                "nv::semantic::unknown_module",
                "nv::semantic::unknown_function",
            ]
        );
        assert_eq!(codes(1), ["nv::semantic::unknown_function"]);
        assert!(codes(2).is_empty());
    }
}
