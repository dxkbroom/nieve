use crate::Diagnostic;
use crate::syntax::ast::Text;

const BUILTIN_TYPES: &[&str] = &[
    "Any", "Bool", "Byte", "Float", "Int", "List", "Map", "Option", "Path", "Result", "String",
    "Text", "Unit",
];

pub(super) fn is_builtin_type(name: &str) -> bool {
    BUILTIN_TYPES.contains(&name)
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
