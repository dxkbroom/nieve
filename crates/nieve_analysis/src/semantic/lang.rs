use std::collections::{HashMap, hash_map::Entry};

use crate::ast::{Annotation, AnnotationContent};

use super::{
    SemanticModel, Type, def_key::ItemKind, module::Modules, records::TypeScope, source_text::Input,
};

pub(super) const ATTRIBUTE: &str = "compiler::lang";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LangItem {
    Result,
    Report,
    Iterator,
    Iterable,
}

impl LangItem {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Result => "result",
            Self::Report => "report",
            Self::Iterator => "iterator",
            Self::Iterable => "iterable",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::Result, Self::Report, Self::Iterator, Self::Iterable]
            .into_iter()
            .find(|role| role.name() == name)
    }

    fn accepts(self, ty: &Type, file: usize) -> bool {
        let (key, arity) = match (self, ty) {
            (Self::Result | Self::Report, Type::Enum(ty)) => (ty.key, ty.arity),
            (Self::Iterator | Self::Iterable, Type::Trait(ty)) => (ty.key, ty.arity),
            _ => return false,
        };
        key.file.index() == file && arity == if self == Self::Result { 2 } else { 1 }
    }
}

pub(super) fn collect(
    files: &[Input<'_>],
    modules: &Modules,
    types: &[TypeScope],
    models: &mut [SemanticModel],
) -> HashMap<LangItem, Type> {
    let mut roles = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        let trusted = modules.core_module(file).is_some();
        let declarations = ast
            .enums
            .iter()
            .map(|item| {
                (
                    item.name.as_ref(),
                    ItemKind::Enum,
                    item.annotations.as_slice(),
                )
            })
            .chain(ast.traits.iter().map(|item| {
                (
                    Some(&item.name),
                    ItemKind::Trait,
                    item.annotations.as_slice(),
                )
            }));
        for (name, kind, annotations) in declarations {
            let model = &mut models[file];
            for annotation in annotations
                .iter()
                .filter(|item| item.name.text == ATTRIBUTE)
            {
                if !trusted {
                    model.report(
                        "nv::semantic::lang_item",
                        "only the bundled package can declare lang items".into(),
                        annotation.name.span.clone(),
                    );
                } else if let Some(role) = role(annotation, model)
                    && let Some(name) = name
                {
                    let ty = types[file].get(name.text.as_str()).filter(|ty| {
                        matches!(
                            (kind, *ty),
                            (ItemKind::Enum, Type::Enum(_)) | (ItemKind::Trait, Type::Trait(_))
                        ) && role.accepts(ty, file)
                    });
                    insert(&mut roles, role, annotation, ty, model);
                }
            }
        }
    }
    roles
}

fn role(annotation: &Annotation, model: &mut SemanticModel) -> Option<LangItem> {
    let AnnotationContent::String(value) = &annotation.content else {
        model.report(
            "nv::semantic::lang_item",
            "a lang item role must be a string literal".into(),
            annotation.name.span.clone(),
        );
        return None;
    };
    let spelling = value.text.trim_matches('"');
    let role = LangItem::parse(spelling);
    if role.is_none() {
        model.report(
            "nv::semantic::lang_item",
            format!("unknown lang item `{spelling}`"),
            value.span.clone(),
        );
    }
    role
}

fn insert(
    roles: &mut HashMap<LangItem, Type>,
    role: LangItem,
    annotation: &Annotation,
    ty: Option<&Type>,
    model: &mut SemanticModel,
) {
    let message = match (ty, roles.entry(role)) {
        (Some(ty), Entry::Vacant(entry)) => {
            entry.insert(ty.clone());
            return;
        }
        (Some(_), Entry::Occupied(_)) => "lang item role is already declared",
        (None, _) => "lang item role requires a declaration of the matching kind and arity",
    };
    model.report(
        "nv::semantic::lang_item",
        message.into(),
        annotation.name.span.clone(),
    );
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    const LOOP: &str = indoc! {r#"
        function sum() -> Int {
            var sum = 0;
            for item in [1, 2] {
                sum = add(sum, item);
            }
            sum
        }
    "#};

    #[test]
    fn a_for_loop_uses_the_role_after_a_bundled_trait_is_renamed() {
        let mut analyzed = Analyzed::source(LOOP);
        assert!(analyzed.diagnostics().is_empty());
        analyzed.edit_bundled(|source| source.replace("Iterable", "Traversable"));
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
    }

    #[test]
    fn a_missing_role_is_reported_at_its_use() {
        let mut analyzed = Analyzed::source(LOOP);
        analyzed.edit_bundled(|source| source.replace(r#"#[compiler::lang("iterable")]"#, ""));
        let diagnostics = analyzed.diagnostics();
        let missing = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "nv::semantic::lang_item")
            .unwrap();
        assert_eq!(missing.message, "missing bundled lang item `iterable`");
        assert_eq!(&LOOP[missing.span.clone()], "[1, 2]");
    }
}
