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

    pub(crate) fn get(&self, key: ItemKey) -> Option<&RequirementInfo> {
        self.by_module
            .get(key.file.index())?
            .values()
            .find(|info| info.key == key)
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
                logger()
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

    #[test]
    fn a_lookup_infers_requires_on_the_enclosing_function() {
        let source = indoc! {r#"
            requirement logger: Int;

            function load() -> Int {
                logger()
            }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let symbol = analyzed
            .symbol_at(source.find("logger()").unwrap())
            .expect("lookup refers to the requirement");
        assert_eq!(symbol.kind, SymbolKind::Requirement);
        let hints = analyzed.analysis().inferred_throws(crate::FileId::new(0));
        let labels: Vec<_> = hints.iter().map(|hint| hint.label.as_str()).collect();
        assert!(
            labels.iter().any(|label| label.contains("requires logger")),
            "{labels:?}"
        );
    }

    #[test]
    fn a_callee_propagates_requires_through_the_call_graph() {
        let source = indoc! {r#"
            requirement logger: Int;

            function inner() -> Int {
                logger()
            }

            function outer() -> Int {
                inner()
            }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let hints = analyzed.analysis().inferred_throws(crate::FileId::new(0));
        let outer = source.find("function outer").unwrap();
        let labels: Vec<_> = hints
            .iter()
            .filter(|hint| hint.offset > outer)
            .map(|hint| hint.label.as_str())
            .collect();
        assert!(
            labels.iter().any(|label| label.contains("requires logger")),
            "{labels:?}"
        );
    }

    #[test]
    fn an_incomplete_requires_clause_is_not_in_contract() {
        let codes: Vec<_> = crate::test_support::diagnostics(indoc! {r#"
            requirement logger: Int;
            requirement replica: Bool;

            function load() -> Int requires replica {
                logger()
            }
        "#})
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect();
        assert!(codes.contains(&Code::RequirementNotInContract), "{codes:?}");
    }

    #[test]
    fn an_unused_requires_name_is_unused_in_contract() {
        let codes: Vec<_> = crate::test_support::diagnostics(indoc! {r#"
            requirement logger: Int;
            requirement replica: Bool;

            function load() -> Int requires logger, replica {
                logger()
            }
        "#})
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect();
        assert!(
            codes.contains(&Code::RequirementUnusedInContract),
            "{codes:?}"
        );
    }

    #[test]
    fn provide_discharges_a_requirement_from_the_caller() {
        let source = indoc! {r#"
            requirement logger: Int;

            function needs() -> Int {
                logger()
            }

            function run() -> Int {
                provide(logger, 1) {
                    needs()
                }
            }
        "#};
        let analyzed = Analyzed::source(source);
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let hints = analyzed.analysis().inferred_throws(crate::FileId::new(0));
        let run = source.find("function run").unwrap();
        let labels: Vec<_> = hints
            .iter()
            .filter(|hint| hint.offset > run)
            .map(|hint| hint.label.as_str())
            .collect();
        assert!(
            labels.iter().all(|label| !label.contains("requires logger")),
            "{labels:?}"
        );
    }

    #[test]
    fn provide_rejects_the_wrong_value_type() {
        let codes: Vec<_> = crate::test_support::diagnostics(indoc! {r#"
            requirement logger: Int;

            function run() -> Int {
                provide(logger, true) {
                    logger()
                }
            }
        "#})
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect();
        assert!(
            codes.contains(&Code::RequirementProviderType),
            "{codes:?}"
        );
    }

    #[test]
    fn provide_warns_when_the_body_never_looks_up() {
        let codes: Vec<_> = crate::test_support::diagnostics(indoc! {r#"
            requirement logger: Int;

            function run() -> Int {
                provide(logger, 1) {
                    0
                }
            }
        "#})
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect();
        assert!(
            codes.contains(&Code::RequirementUnusedProvide),
            "{codes:?}"
        );
    }
}
