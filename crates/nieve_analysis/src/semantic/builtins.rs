use std::collections::{HashMap, HashSet};

use nieve_base::Name;

use crate::{
    Code, Diagnostic,
    syntax::ast::{SourceFile, Text},
};

use super::{core, module::normalize, types::Primitive};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct BuiltinTypeInfo {
    pub(crate) parameters: Box<[Name]>,
    pub(super) module: usize,
    pub(super) declaration: usize,
    pub(super) primitive: Primitive,
}

impl BuiltinTypeInfo {
    pub(crate) fn key(&self) -> super::DefKey {
        super::DefKey::BuiltinType {
            module: self.module,
            declaration: self.declaration,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum LiteralDefault {
    Integer,
    Fractional,
    Elements,
    Entries,
}

impl LiteralDefault {
    const ALL: [Self; 4] = [
        Self::Integer,
        Self::Fractional,
        Self::Elements,
        Self::Entries,
    ];

    pub(super) fn role(self) -> super::lang::Role {
        match self {
            Self::Integer => super::lang::Role::DefaultInteger,
            Self::Fractional => super::lang::Role::DefaultFractional,
            Self::Elements => super::lang::Role::DefaultElements,
            Self::Entries => super::lang::Role::DefaultEntries,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EffectOperator {
    ErrorsOf,
    WithoutErrors,
    Satisfy,
}

/// Bundled type declarations and literal defaults, derived from one analysis's core library.
pub(crate) struct CoreTypes {
    types: HashMap<String, BuiltinTypeInfo>,
    prelude_types: HashMap<String, String>,
    literal_defaults: [Option<Name>; 4],
    boolean_type: Option<Primitive>,
    effect_operators: HashMap<Name, EffectOperator>,
}

impl CoreTypes {
    /// Index the bundled type declarations by their exported and qualified names.
    ///
    /// # Panics
    ///
    /// Panics when the bundled package declares an unknown primitive or a duplicate name, which
    /// is a build defect.
    pub(crate) fn new(asts: &[SourceFile]) -> Self {
        let prelude = asts
            .iter()
            .position(super::lang::is_prelude)
            .expect("bundled prelude role");
        let scope_schema = super::scope::ScopeSchema::new(
            core::SOURCES
                .iter()
                .zip(asts)
                .enumerate()
                .map(|(file, ((module, _), ast))| (file, *module, ast)),
        );
        let prelude = scope_schema.decode(&asts[prelude]);
        let mut exports = HashSet::new();
        let mut prelude_types = HashMap::new();
        for export in prelude.exports.iter().filter(|export| export.types) {
            let module = normalize(export.module.text.as_str());
            for member in &export.members {
                exports.insert((module.clone(), member.text));
                prelude_types.insert(
                    member.text.to_string(),
                    format!("{module}::{}", member.text),
                );
            }
        }
        let mut types = HashMap::new();
        let mut literal_defaults = [None; 4];
        for (module, ast) in asts.iter().enumerate() {
            let path = format!("nv::{}", core::SOURCES[module].0);
            for (declaration, ty) in ast.types.iter().enumerate() {
                if let Some(role) = super::lang::role_of(&ty.annotations)
                    && let Some(slot) = LiteralDefault::ALL
                        .iter()
                        .position(|item| item.role() == role)
                {
                    literal_defaults[slot] = Some(match LiteralDefault::ALL[slot] {
                        LiteralDefault::Elements | LiteralDefault::Entries => {
                            Name::new(&format!("{path}::{}", ty.name.text))
                        }
                        _ => ty.name.text,
                    });
                }
                let primitive = ty.target.as_ref().map_or(ty, |target| {
                    let target_name = target
                        .named()
                        .expect("nv type alias names a type in its module")
                        .0
                        .text;
                    ast.types
                        .iter()
                        .find(|item| item.name.text == target_name && item.target.is_none())
                        .expect("nv type alias resolves to a primitive in its module")
                });
                let Some(hook) = core::annotation(&primitive.annotations, "compiler::primitive")
                else {
                    continue;
                };
                let primitive = Primitive::from_hook(hook)
                    .unwrap_or_else(|| panic!("unknown compiler primitive `{hook}`"));
                let info = BuiltinTypeInfo {
                    parameters: ty.parameters.iter().map(|name| name.text).collect(),
                    primitive,
                    module,
                    declaration,
                };
                assert!(
                    types
                        .insert(format!("{path}::{}", ty.name.text), info.clone())
                        .is_none()
                );
                if exports.contains(&(path.clone(), ty.name.text)) {
                    assert!(types.insert(ty.name.text.to_string(), info).is_none());
                }
            }
        }
        let mut boolean_cases = [None; 2];
        for (module, ast) in asts.iter().enumerate() {
            let path = format!("nv::{}", core::SOURCES[module].0);
            for constant in &ast.constants {
                let role = super::lang::role_of(&constant.annotations);
                let (index, spelling) = match role {
                    Some(super::lang::Role::BoolFalse) => (0, "false"),
                    Some(super::lang::Role::BoolTrue) => (1, "true"),
                    _ => continue,
                };
                let Some(crate::ast::Expr::Boolean(value)) = &constant.value else {
                    continue;
                };
                let Some((name, [])) = constant.ty.as_ref().and_then(|ty| ty.named()) else {
                    continue;
                };
                if value.text.as_str() == spelling {
                    boolean_cases[index] = types
                        .get(&format!("{path}::{}", name.text))
                        .map(|info| info.primitive);
                }
            }
        }
        let boolean_type = boolean_cases[0].filter(|ty| Some(*ty) == boolean_cases[1]);
        let mut effect_operators = HashMap::new();
        // Effect operators are lang-item type constructors such as `pub type errors_of<E>;`.
        for (module, ast) in asts.iter().enumerate() {
            for declaration in &ast.types {
                let operator = match super::lang::role_of(&declaration.annotations) {
                    Some(super::lang::Role::ErrorsOf) => EffectOperator::ErrorsOf,
                    Some(super::lang::Role::WithoutErrors) => EffectOperator::WithoutErrors,
                    Some(super::lang::Role::Satisfy) => EffectOperator::Satisfy,
                    _ => continue,
                };
                effect_operators.insert(declaration.name.text, operator);
                for prefix in super::module::bundled_prefixes(core::SOURCES[module].0) {
                    let path = format!("{prefix}::{}", declaration.name.text);
                    effect_operators.insert(Name::new(&path), operator);
                }
            }
        }

        Self {
            types,
            prelude_types,
            literal_defaults,
            boolean_type,
            effect_operators,
        }
    }

    pub(super) fn effect_operator(&self, name: Name) -> Option<EffectOperator> {
        self.effect_operators
            .get(&Name::new(&normalize(name.as_str())))
            .copied()
    }

    pub(super) fn boolean_type(&self) -> Option<Primitive> {
        self.boolean_type
    }

    pub(super) fn literal_default(&self, kind: LiteralDefault) -> Option<Name> {
        self.literal_defaults[kind as usize]
    }

    pub(crate) fn info(&self, name: &str) -> Option<&BuiltinTypeInfo> {
        self.types.get(name)
    }

    /// The qualified path of a type the prelude exports under `name`.
    pub(super) fn prelude_path(&self, name: &str) -> Option<String> {
        if name.contains("::") {
            return None;
        }
        self.prelude_types.get(name).cloned().or_else(|| {
            self.info(name)
                .map(|info| format!("nv::{}::{name}", core::SOURCES[info.module].0))
        })
    }

    pub(super) fn is_builtin_type(&self, name: &str) -> bool {
        self.info(name)
            .is_some_and(|info| info.parameters.is_empty())
    }

    /// Short names the prelude exports for type positions (`Int`, `Never`, …).
    pub(super) fn type_names(&self) -> impl Iterator<Item = &str> {
        self.types.keys().map(String::as_str)
    }

    pub(crate) fn prelude_type_names(&self) -> impl Iterator<Item = &str> {
        self.prelude_types.keys().map(String::as_str)
    }

    pub(super) fn check_type(&self, diagnostics: &mut Vec<Diagnostic>, ty: &Text) {
        if !self.is_builtin_type(ty.text.as_str()) {
            diagnostics.push(
                Code::UnknownType
                    .diagnostic(format!("unknown type `{}`", ty.text), ty.span.clone()),
            );
        }
    }

    /// The type a bundled name denotes, if it names a bundled type.
    pub(super) fn builtin_type(&self, name: &str) -> Option<super::types::Type> {
        self.info(name)
            .map(|info| super::types::Type::Builtin(info.primitive))
    }
}

#[cfg(test)]
mod tests {
    use super::{CoreTypes, Primitive};
    use crate::semantic::core;

    #[test]
    fn indexes_the_bundled_primitive_declarations_and_aliases() {
        let asts = core::CoreLibrary::parse().asts();
        let types = CoreTypes::new(&asts);
        let mut seen = Vec::new();
        for ast in &asts {
            for ty in ast.types.iter().filter(|ty| ty.target.is_none()) {
                let Some(hook) = core::annotation(&ty.annotations, "compiler::primitive") else {
                    continue;
                };
                let primitive = Primitive::from_hook(hook).unwrap();
                seen.push(primitive);
            }
        }
        seen.sort();
        assert_eq!(
            seen,
            Primitive::ALL,
            "every primitive is declared exactly once"
        );
        assert_eq!(
            types.info("Int").map(|info| info.primitive),
            types.info("Int64").map(|info| info.primitive)
        );
        assert_eq!(
            types.info("nv::num::Byte").map(|info| info.primitive),
            Some(Primitive::UInt8)
        );
    }
}
