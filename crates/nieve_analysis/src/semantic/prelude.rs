//! Shadowing rules for the bundled prelude.
//!
//! Local declarations and explicit imports rank above the prelude. A declaration that takes a
//! prelude name hides the bundled one in its module and reports a warning. The bundled item stays
//! reachable through its qualified `nv::` path, and the `nv` root itself is reserved.

use std::collections::HashMap;

use nieve_base::Name;

use super::{
    def_key::{ItemKey, ItemKind},
    model::{DefKey, SemanticModel},
    module::{Modules, path_name},
};
use crate::Diagnostic;

/// Warning reported when a declaration hides a prelude name.
pub(crate) const SHADOWS_PRELUDE: &str = "nv::semantic::shadows_prelude";
/// Error reported when user code tries to rebind the reserved `nv` root.
pub(crate) const RESERVED_NAME: &str = "nv::semantic::reserved_name";
/// The package root that user code cannot rebind.
pub(super) const RESERVED_ROOT: &str = "nv";

/// The callable and operation names the prelude exports, with their qualified paths.
fn members(files: &[super::source_text::Input<'_>], modules: &Modules) -> HashMap<Name, String> {
    let prelude = modules
        .resolve(modules.core_file(), "nv::prelude")
        .expect("bundled prelude");
    files[prelude]
        .0
        .exports
        .iter()
        .filter(|export| !export.types)
        .flat_map(|export| {
            let module = path_name(&export.path);
            export
                .members
                .iter()
                .map(move |member| (member.text, format!("{module}::{}", member.text)))
        })
        .collect()
}

/// Report declarations that shadow the prelude and imports that rebind `nv`.
pub(super) fn check(
    files: &[super::source_text::Input<'_>],
    modules: &Modules,
    models: &mut [SemanticModel],
) {
    let members = members(files, modules);
    for (file, (ast, _)) in files.iter().enumerate() {
        if modules.core_module(file).is_some() {
            continue;
        }
        let model = &mut models[file];
        for import in &ast.imports {
            if let Some(alias) = import
                .alias
                .as_ref()
                .filter(|alias| alias.text == RESERVED_ROOT)
            {
                model.diagnostics.push(Diagnostic {
                    code: RESERVED_NAME,
                    message: "`nv` is reserved for the bundled package".into(),
                    span: alias.span.clone(),
                });
            }
        }
        for (ordinal, declaration) in ast.structs.iter().enumerate() {
            let Some(name) = &declaration.name else {
                continue;
            };
            let Some(path) = model.core.prelude_path(name.text.as_str()) else {
                continue;
            };
            model.provenance.insert(
                DefKey::Item(ItemKey::new(file, ItemKind::Struct, ordinal)),
                format!("Shadows `{path}` from the prelude"),
            );
            shadowed(model, "struct", name, &path);
        }
        let callables = ast
            .functions
            .iter()
            .filter_map(|function| function.name.as_ref().map(|name| ("function", name)))
            .chain(
                ast.operations
                    .iter()
                    .map(|operation| ("operation", &operation.name)),
            );
        for (kind, name) in callables {
            if let Some(path) = members.get(&name.text) {
                shadowed(model, kind, name, path);
            }
        }
    }
}

fn shadowed(model: &mut SemanticModel, kind: &str, name: &crate::ast::Text, path: &str) {
    model.diagnostics.push(Diagnostic {
        code: SHADOWS_PRELUDE,
        message: format!(
            "{kind} `{}` shadows `{path}` from the prelude; use `{path}` to reach the bundled one",
            name.text
        ),
        span: name.span.clone(),
    });
}
