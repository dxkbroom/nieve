use crate::Diagnostic;
use crate::syntax::ast::Text;

pub struct IntrinsicHover {
    pub description: &'static str,
    pub signature: String,
}

pub(super) enum Intrinsic {
    Add,
    Subtract,
    Divide,
    LessThan,
    Throw,
}

impl Intrinsic {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "add" => Self::Add,
            "subtract" => Self::Subtract,
            "divide" => Self::Divide,
            "less_than" => Self::LessThan,
            "throw" => Self::Throw,
            _ => return None,
        })
    }

    pub(super) fn arity(&self) -> usize {
        if matches!(self, Self::Throw) { 1 } else { 2 }
    }

    pub(super) fn result_type(&self) -> &'static str {
        match self {
            Self::Throw => "Never",
            Self::LessThan => "Bool",
            _ => "Int",
        }
    }

    pub(super) fn hover(
        &self,
        name: &str,
        error: Option<super::types::Type<'_>>,
    ) -> IntrinsicHover {
        let description = match self {
            Self::Add => "Adds two integers. Corresponds to `nv::op::add`.",
            Self::Subtract => "Subtracts the second integer from the first.",
            Self::Divide => "Divides the first integer by the second.",
            Self::LessThan => "Returns true when the first integer is smaller than the second.",
            Self::Throw => "Raises a typed error and ends the current path.",
        };
        let signature = if matches!(self, Self::Throw) {
            match error {
                Some(error) => format!("function throw(_ error: {error}) -> Never throws {error}"),
                None => "function <E> throw(_ error: E) -> Never throws E".into(),
            }
        } else {
            format!(
                "function {name}(_ left: Int, _ right: Int) -> {}",
                self.result_type()
            )
        };
        IntrinsicHover {
            description,
            signature,
        }
    }
}

const BUILTIN_TYPES: &[&str] = &[
    "Any", "Bool", "Byte", "Float", "Float32", "Float64", "Int", "Int8", "Int16", "Int32", "Int64",
    "Int128", "UInt", "UInt8", "UInt16", "UInt32", "UInt64", "UInt128", "Never", "Path", "String",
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

pub(super) fn type_arity(name: &str) -> Option<usize> {
    match name {
        "List" | "Set" | "Option" => Some(1),
        "Map" | "IndexMap" | "Result" | "Entry" => Some(2),
        _ => None,
    }
}

pub(super) fn builtin_type(name: &str) -> super::types::Type<'_> {
    super::types::Type::Builtin(match name {
        "Int64" => "Int",
        "Float64" => "Float",
        "UInt64" => "UInt",
        "Byte" => "UInt8",
        name => name,
    })
}
