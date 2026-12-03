use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use crate::{Diagnostic, syntax::ast::Text};

use super::{core, module::path_name};

pub(crate) struct BuiltinTypeInfo {
    pub(crate) parameters: Box<[&'static str]>,
    pub(crate) description: &'static str,
    pub(super) module: usize,
    pub(super) declaration: usize,
    pub(super) canonical: &'static str,
    pub(super) primitive: &'static str,
}

pub(crate) fn builtin_type_info(name: &str) -> Option<&'static BuiltinTypeInfo> {
    static TYPES: OnceLock<HashMap<String, BuiltinTypeInfo>> = OnceLock::new();
    TYPES
        .get_or_init(|| {
            let asts = core::CoreLibrary::parse().asts();
            let prelude = core::SOURCES
                .iter()
                .position(|(name, _)| *name == "prelude")
                .unwrap();
            let exports: HashSet<_> = asts[prelude]
                .exports
                .iter()
                .filter(|export| export.types)
                .flat_map(|export| {
                    let module = path_name(&export.path);
                    export
                        .members
                        .iter()
                        .map(move |member| (module.clone(), member.text))
                })
                .collect();
            let mut types = HashMap::new();
            for (module, ast) in asts.iter().enumerate() {
                let path = format!("nv::{}", core::SOURCES[module].0);
                for (declaration, ty) in ast.types.iter().enumerate() {
                    let primitive = ty.target.as_ref().map_or(ty, |target| {
                        ast.types
                            .iter()
                            .find(|item| {
                                item.name.text == target.name.text && item.target.is_none()
                            })
                            .expect("nv type alias resolves to a primitive in its module")
                    });
                    let canonical = core::annotation(&primitive.annotations, "compiler::display")
                        .unwrap_or(primitive.name.text);
                    let primitive = core::annotation(&primitive.annotations, "compiler::primitive")
                        .expect("bundled primitive names a compiler type");
                    let info = || BuiltinTypeInfo {
                        parameters: ty.parameters.iter().map(|name| name.text).collect(),
                        description: core::annotation(&ty.annotations, "meta::doc")
                            .unwrap_or_default(),
                        canonical,
                        primitive,
                        module,
                        declaration,
                    };
                    assert!(
                        types
                            .insert(format!("{path}::{}", ty.name.text), info())
                            .is_none()
                    );
                    if exports.contains(&(path.clone(), ty.name.text)) {
                        assert!(types.insert(ty.name.text.to_owned(), info()).is_none());
                    }
                }
            }
            types
        })
        .get(name)
}

pub(super) fn is_builtin_type(name: &str) -> bool {
    builtin_type_info(name).is_some_and(|info| info.parameters.is_empty())
}

pub(super) fn check_type(diagnostics: &mut Vec<Diagnostic>, ty: &Text<'_>) {
    if !is_builtin_type(ty.text) {
        diagnostics.push(Diagnostic {
            code: "nv::semantic::unknown_type",
            message: format!("unknown type `{}`", ty.text),
            span: ty.span.clone(),
        });
    }
}

pub(super) fn builtin_type(name: &str) -> super::types::Type<'_> {
    super::types::Type::Builtin(builtin_type_info(name).map_or(name, |ty| ty.canonical))
}
