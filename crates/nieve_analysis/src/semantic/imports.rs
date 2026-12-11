use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{Code, Diagnostic, ast::Text};
use nieve_base::Name;

use super::{
    constant::ConstValue,
    def_key::{DefKey, ItemKey},
    model::{FunctionInfo, Reference, SemanticModel, SymbolKind},
    module::{Modules, normalize},
    operations::Operations,
    resolve::Families,
    scope::ModuleSelection,
    source_text::Input,
};

enum Member {
    Operation(ItemKey),
    Callables(Vec<usize>),
    Attribute,
}

pub(super) type ImportedAttributes = HashMap<Name, Vec<ItemKey>>;

pub(super) fn resolve_imports(
    modules: &Modules,
    files: &[Input<'_>],
    functions: &[FunctionInfo],
    families: &mut [Families],
    names: &mut [Families],
    models: &mut [SemanticModel],
    operations: &mut Operations,
) -> Vec<ImportedAttributes> {
    // Resolve against the declarations before introducing any imported names. The result
    // contains only the names selected by attributes, so an import cannot re-export a
    // preceding import and modules with no imports need no copy of their overload tables.
    let imports: Vec<_> = modules
        .selections
        .iter()
        .enumerate()
        .flat_map(|(file, selections)| {
            selections
                .imports
                .iter()
                .filter(|import| !import.types && !import.requirements)
                .map(move |import| (file, import))
        })
        .map(|(file, import)| {
            let members = import.target.map_or_else(Vec::new, |target| {
                import
                    .members
                    .iter()
                    .map(|member| {
                        let (private_attributes, attributes) = attribute_members(
                            &files[target].0.attributes,
                            target,
                            file,
                            member.text,
                        );
                        let resolved = resolve_member(
                            import,
                            member,
                            &families[target],
                            functions,
                            operations,
                            (!attributes.is_empty(), private_attributes),
                        );
                        (attributes, resolved)
                    })
                    .collect()
            });
            (file, import, members)
        })
        .collect();
    let mut aliases = vec![HashSet::new(); models.len()];
    let mut attribute_imports = vec![ImportedAttributes::new(); models.len()];
    for (file, import, members) in imports {
        let model = &mut models[file];
        if import.target.is_none() {
            model.diagnostics.push(modules.unresolved_import(
                file,
                &normalize(import.module.text.as_str()),
                import.module.span.clone(),
            ));
            continue;
        }
        if let Some(alias) = &import.alias {
            if !aliases[file].insert(alias.text) {
                report(
                    model,
                    Code::ImportConflict,
                    format!("module alias `{}` is already in scope", alias.text),
                    alias.span.clone(),
                );
            } else {
                import.store(file, model, ConstValue::String(alias.text.to_string()));
            }
            continue;
        }
        let mut values = Vec::with_capacity(members.len());
        for (member, (attributes, resolved)) in import.members.iter().zip(members) {
            if !attributes.is_empty() {
                attribute_imports[file]
                    .entry(member.text)
                    .or_insert_with(|| attributes.clone());
            }
            let mut keys: Vec<_> = attributes.into_iter().map(DefKey::Item).collect();
            match resolved {
                Ok(Member::Operation(id)) => {
                    let Some(target) = operations.bind_import(
                        file,
                        id,
                        member,
                        model,
                        names[file].contains_key(&member.text),
                    ) else {
                        continue;
                    };
                    keys.push(target);
                }
                Ok(Member::Callables(indices)) => {
                    if names[file].contains_key(&member.text) {
                        report(
                            model,
                            Code::ImportConflict,
                            format!("name `{}` is already in scope", member.text),
                            member.span.clone(),
                        );
                        continue;
                    }
                    if let [index] = indices.as_slice() {
                        let target = functions[*index].definition;
                        model.references.push(Reference {
                            span: member.span.clone(),
                            target,
                            kind: SymbolKind::Function,
                        });
                        model.import_members.push((member.span.clone(), target));
                    }
                    keys.extend(indices.iter().map(|&index| functions[index].definition));
                    families[file].insert(member.text, indices.clone());
                    names[file].insert(member.text, indices);
                }
                Ok(Member::Attribute) => {
                    if let [key] = keys.as_slice() {
                        model.references.push(Reference {
                            span: member.span.clone(),
                            target: *key,
                            kind: SymbolKind::Attribute,
                        });
                        model.import_members.push((member.span.clone(), *key));
                    }
                }
                Err(error) => {
                    model.diagnostics.push(error);
                    continue;
                }
            }
            values.push(ConstValue::Callables(keys));
        }
        if values.len() == import.members.len() {
            import.store(file, model, ConstValue::List(values));
        }
    }
    attribute_imports
}

fn resolve_member(
    import: &ModuleSelection,
    member: &Text,
    family: &Families,
    functions: &[FunctionInfo],
    operations: &Operations,
    (public_attribute, private_attribute): (bool, bool),
) -> Result<Member, Diagnostic> {
    let target = import.target.expect("member resolution requires a module");
    if let Some(operation) = operations.declared_in(target, member.text) {
        return Ok(Member::Operation(operation));
    }
    let private = || {
        Code::PrivateMember.diagnostic(
            format!(
                "member `{}` in module `{}` is private",
                member.text,
                normalize(import.module.text.as_str())
            ),
            member.span.clone(),
        )
    };
    if let Some(members) = family.get(&member.text) {
        let indices: Vec<_> = members
            .iter()
            .copied()
            .filter(|&index| functions[index].public && functions[index].owner.is_none())
            .collect();
        return if indices.is_empty() {
            Err(private())
        } else {
            Ok(Member::Callables(indices))
        };
    }
    if public_attribute {
        return Ok(Member::Attribute);
    }
    if private_attribute {
        return Err(private());
    }
    Err(Code::UnknownMember.diagnostic(
        format!(
            "module `{}` has no member `{}`",
            normalize(import.module.text.as_str()),
            member.text
        ),
        member.span.clone(),
    ))
}

fn attribute_members(
    attributes: &[crate::ast::AttributeDeclaration],
    target: usize,
    file: usize,
    member: Name,
) -> (bool, Vec<ItemKey>) {
    let mut private = false;
    let keys = attributes
        .iter()
        .filter(|item| item.name.text == member)
        .enumerate()
        .filter_map(|(ordinal, item)| {
            if item.public || file == target {
                Some(ItemKey::new(
                    target,
                    super::def_key::ItemKind::Attribute,
                    member,
                    ordinal,
                ))
            } else {
                private = true;
                None
            }
        })
        .collect();
    (private, keys)
}

/// Bind the prelude from its resolved callable and operation identities. Explicit imports and
/// local declarations have already been installed and retain precedence.
pub(super) fn install_prelude(
    modules: &Modules,
    names: &[Families],
    functions: &[FunctionInfo],
    families: &mut [Families],
    operations: &mut Operations,
    models: &mut [SemanticModel],
) -> HashMap<Name, String> {
    let Some(prelude) = modules.prelude() else {
        return HashMap::new();
    };
    let selections: Vec<_> = modules.selections[prelude]
        .exports
        .iter()
        .filter(|export| !export.types)
        .filter_map(|export| {
            let target = export.target?;
            let members: Vec<_> = export
                .members
                .iter()
                .map(|member| {
                    (
                        member,
                        families[target].get(&member.text).cloned(),
                        operations.declared_in(target, member.text),
                    )
                })
                .collect();
            Some((export, members))
        })
        .collect();
    let mut exported = HashMap::new();
    for (export, members) in selections {
        let mut values = Vec::with_capacity(members.len());
        for (member, entries, operation) in members {
            let mut keys = Vec::new();
            if let Some(entries) = entries {
                keys.extend(entries.iter().map(|&index| functions[index].definition));
                for family in families.iter_mut() {
                    family.entry(member.text).or_insert_with(|| entries.clone());
                }
            }
            if let Some(id) = operation {
                operations.bind_prelude(id, member.text, names);
                keys.push(DefKey::Item(id));
            }
            if keys.is_empty() {
                continue;
            }
            if let [key] = keys.as_slice() {
                let kind = if matches!(key, DefKey::Item(item) if item.kind == super::def_key::ItemKind::Operation)
                {
                    SymbolKind::Operation
                } else {
                    SymbolKind::Function
                };
                models[prelude].references.push(Reference {
                    span: member.span.clone(),
                    target: *key,
                    kind,
                });
            }
            exported.insert(
                member.text,
                format!(
                    "{}::{}",
                    normalize(export.module.text.as_str()),
                    member.text
                ),
            );
            values.push(ConstValue::Callables(keys));
        }
        if values.len() == export.members.len() {
            export.store(prelude, &mut models[prelude], ConstValue::List(values));
        }
    }
    exported
}

fn report(model: &mut SemanticModel, code: Code, message: String, span: Range<usize>) {
    model.diagnostics.push(code.diagnostic(message, span));
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use crate::test_support::Analyzed;

    fn codes(analyzed: &Analyzed, file: &str) -> Vec<Code> {
        analyzed
            .analysis()
            .diagnostics(analyzed.file(file))
            .iter()
            .map(|diagnostic| Code::of(diagnostic).expect("a declared code"))
            .collect()
    }

    #[test]
    fn scope_attributes_keep_resolved_overloads_types_and_attribute_identities() {
        use super::{ConstValue, DefKey};
        use indoc::indoc;

        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                (
                    "/app/src/main.nv",
                    indoc! {r#"
                    #![scope::import(config, members: [port, note])]
                    #![scope::import(config, types: [Request])]
                    #![scope::import(config, as: Config)]
                    #[note()]
                    function main(_ request: Request) -> Int { Config::port(port()) }
                "#},
                ),
                (
                    "/app/src/config.nv",
                    indoc! {r#"
                    pub struct Record {}
                    pub type Request = Record;
                    pub attribute note();
                    pub function port() -> Int { 80 }
                    pub function port(_ fallback: Int) -> Int { fallback }
                "#},
                ),
            ],
            "/app",
        );
        let file = analyzed.file("src/main.nv");
        let config = analyzed.file("src/config.nv");
        assert!(
            analyzed.analysis().diagnostics(file).is_empty(),
            "{:?}",
            analyzed.analysis().diagnostics(file)
        );
        let stored: Vec<_> = analyzed
            .analysis()
            .model(file.index())
            .attribute_values
            .iter()
            .filter_map(|(owner, attribute)| {
                if *owner != DefKey::Module(file) || attribute.attribute.name != "import" {
                    return None;
                }
                let ConstValue::Record { fields, .. } = &attribute.value else {
                    return None;
                };
                Some(fields.as_slice())
            })
            .collect();
        assert_eq!(stored.len(), 3);
        assert!(stored.iter().all(|values| matches!(values,
            [(_, ConstValue::Module(module)), _] if *module == config
        )));
        assert!(stored.iter().any(|values| matches!(&values[1].1,
            ConstValue::String(alias) if alias == "Config"
        )));
        assert!(stored.iter().any(|values| matches!(&values[1].1,
            ConstValue::List(list) if matches!(list.as_slice(), [ConstValue::Type(DefKey::Item(key))] if key.name == "Request" && key.file == config)
        )));
        assert!(stored.iter().any(|values| matches!(&values[1].1,
            ConstValue::List(list) if matches!(list.as_slice(),
                [ConstValue::Callables(overloads), ConstValue::Callables(attributes)]
                if matches!(overloads.as_slice(), [DefKey::Function(left), DefKey::Function(right)]
                    if left.file == config && right.file == config && left.overload != right.overload)
                && matches!(attributes.as_slice(), [DefKey::Item(key)] if key.name == "note" && key.file == config)
            )
        )));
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
                Code::PrivateMember,
                Code::UnknownMember,
                Code::ImportConflict,
                Code::UnknownModule,
                Code::UnknownFunction,
            ]
        );
        assert_eq!(codes(&analyzed, "src/sibling.nv"), [Code::UnknownFunction]);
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
        assert!(undeclared.contains(&Code::UnknownModule), "{undeclared:?}");
    }
}
