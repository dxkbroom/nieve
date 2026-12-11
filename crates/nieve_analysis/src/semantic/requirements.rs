//! `requirement` declarations and the `requirements:` import selector.

use std::collections::HashMap;

use nieve_base::Name;

use super::{
    constant::ConstValue,
    def_key::{DefKey, ItemKey, ItemKind},
    model::{Declaration, Reference, SemanticModel, SymbolKind},
    module::{Modules, normalize},
    records::TypeScope,
    scope::ModuleSelection,
    source_text::Input,
    types::Type,
};
use crate::Code;

#[derive(Clone)]
pub(crate) struct RequirementInfo {
    pub(crate) key: ItemKey,
    pub(crate) public: bool,
    /// Declared value type; lookups and `provide` typing use this in later PRs.
    #[allow(dead_code)]
    pub(crate) ty: Type,
}

#[derive(Default)]
pub(crate) struct Requirements {
    by_module: Vec<HashMap<Name, RequirementInfo>>,
    /// Local declarations plus imports visible in each file.
    bindings: Vec<HashMap<Name, RequirementInfo>>,
}

impl Requirements {
    pub(super) fn declare(
        files: &[Input<'_>],
        modules: &Modules,
        types: &[TypeScope],
        models: &mut [SemanticModel],
    ) -> Self {
        let mut requirements = Self {
            by_module: vec![HashMap::new(); files.len()],
            bindings: vec![HashMap::new(); files.len()],
        };
        for (file, (ast, source)) in files.iter().enumerate() {
            let mut ordinals = HashMap::<Name, usize>::new();
            for item in &ast.requirements {
                let ordinal = ordinals.entry(item.name.text).or_default();
                if *ordinal > 0 {
                    models[file]
                        .diagnostics
                        .push(Code::DuplicateDeclaration.diagnostic(
                            format!("requirement `{}` is already declared", item.name.text),
                            item.name.span.clone(),
                        ));
                }
                let key = ItemKey::new(file, ItemKind::Requirement, item.name.text, *ordinal);
                *ordinal += 1;
                let ty = models[file]
                    .resolve_type(&item.ty, &[], None, &types[file])
                    .unwrap_or(Type::Hole);
                let visibility = if item.public { "pub " } else { "" };
                let type_text = source.get(item.ty.span.clone()).unwrap_or("?");
                models[file].declarations.push(Declaration {
                    id: DefKey::Item(key),
                    span: item.name.span.clone(),
                    signature: format!("{visibility}requirement {}: {type_text};", item.name.text)
                        .into(),
                    kind: SymbolKind::Requirement,
                });
                let allowed: &[_] =
                    if modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems) {
                        &[super::lang::ATTRIBUTE]
                    } else {
                        &[]
                    };
                super::core::check_annotations(&item.annotations, allowed, &mut models[file]);
                let info = RequirementInfo {
                    key,
                    public: item.public,
                    ty,
                };
                requirements.by_module[file].insert(item.name.text, info.clone());
                requirements.bindings[file].insert(item.name.text, info);
            }
        }
        requirements
    }

    pub(super) fn resolve_imports(&mut self, modules: &Modules, models: &mut [SemanticModel]) {
        for (file, selections) in modules.selections.iter().enumerate() {
            for import in selections
                .imports
                .iter()
                .filter(|import| import.requirements)
            {
                select(self, modules, models, file, import, true);
            }
            for export in selections
                .exports
                .iter()
                .filter(|export| export.requirements)
            {
                select(self, modules, models, file, export, false);
            }
        }
    }

    pub(crate) fn lookup(&self, file: usize, name: Name) -> Option<&RequirementInfo> {
        self.bindings.get(file)?.get(&name)
    }

    pub(crate) fn in_module(&self, file: usize, name: Name) -> Option<&RequirementInfo> {
        self.by_module.get(file)?.get(&name)
    }

    pub(crate) fn names_in(&self, file: usize) -> impl Iterator<Item = (Name, &RequirementInfo)> {
        self.bindings
            .get(file)
            .into_iter()
            .flat_map(|map| map.iter().map(|(name, info)| (*name, info)))
    }
}

fn select(
    requirements: &mut Requirements,
    modules: &Modules,
    models: &mut [SemanticModel],
    file: usize,
    selection: &ModuleSelection,
    bind: bool,
) {
    let Some(target) = selection.target else {
        models[file].diagnostics.push(modules.unresolved_import(
            file,
            &normalize(selection.module.text.as_str()),
            selection.module.span.clone(),
        ));
        return;
    };
    let mut values = Vec::with_capacity(selection.members.len());
    for member in &selection.members {
        let local = member.text;
        match requirements.by_module[target].get(&local) {
            Some(info) if !info.public && file != target => {
                models[file].report(
                    Code::PrivateMember,
                    format!("requirement `{local}` is private"),
                    member.span.clone(),
                );
            }
            Some(info) => {
                if bind && requirements.bindings[file].contains_key(&local) {
                    models[file].report(
                        Code::ImportConflict,
                        format!("requirement `{local}` is already in scope"),
                        member.span.clone(),
                    );
                    continue;
                }
                models[file].references.push(Reference {
                    span: member.span.clone(),
                    target: DefKey::Item(info.key),
                    kind: SymbolKind::Requirement,
                });
                values.push(ConstValue::Requirement(DefKey::Item(info.key)));
                if bind {
                    requirements.bindings[file].insert(local, info.clone());
                }
            }
            None => {
                models[file].report(
                    Code::UnknownMember,
                    format!("requirement `{local}` is absent from this module"),
                    member.span.clone(),
                );
            }
        }
    }
    if values.len() == selection.members.len() {
        selection.store(file, &mut models[file], ConstValue::List(values));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Code, test_support::Analyzed};
    use indoc::indoc;
    use nieve_syntax::SymbolKind;

    #[test]
    fn requirement_codes_remain_reportable() {
        // Inference, provide, roots and grants land in later PRs; keep the report path
        // exercised so the declarations stay covered until then.
        for code in [
            Code::RequirementUnsatisfied,
            Code::RequirementNotInContract,
            Code::RequirementProviderType,
            Code::RequirementHostOnly,
            Code::RequirementRuntimeInComptime,
            Code::RequirementUnusedInContract,
            Code::RequirementUnusedProvide,
            Code::RequirementUndeclaredGrant,
        ] {
            let diagnostic = code.diagnostic(code.documentation(), 0..1);
            assert_eq!(Code::of(&diagnostic), Some(code));
        }
    }

    #[test]
    fn a_requirement_reference_points_at_its_declaration() {
        let main = indoc! {r#"
            #![scope::import(log, requirements: [logger])]

            function load() -> Int requires logger {
                1
            }
        "#};
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                (
                    "/app/src/log.nv",
                    indoc! {r#"
                        #[meta::doc(#:md("Where log lines go."))]
                        pub requirement logger: Int;
                    "#},
                ),
                ("/app/src/main.nv", main),
            ],
            "/app",
        );
        let file = analyzed.file("src/main.nv");
        assert!(
            analyzed.analysis().diagnostics(file).is_empty(),
            "{:?}",
            analyzed.analysis().diagnostics(file)
        );
        let (definition, symbol) = analyzed
            .analysis()
            .symbol_at(file, main.find("logger").unwrap())
            .expect("a symbol at the imported requirement");
        assert_eq!(definition, analyzed.file("src/log.nv"));
        assert_eq!(symbol.kind, SymbolKind::Requirement);
        assert_eq!(symbol.signature, "pub requirement logger: Int;");
        assert_eq!(symbol.documentation.as_deref(), Some("Where log lines go."));
    }
}
