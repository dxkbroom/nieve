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

pub(crate) struct BuiltinTypeInfo {
    pub(crate) parameters: &'static [&'static str],
    pub(crate) description: &'static str,
}

pub(crate) fn builtin_type_info(name: &str) -> Option<BuiltinTypeInfo> {
    let (parameters, description): (&[_], _) = match name {
        "List" => (
            &["T"],
            "An ordered collection of elements of type `T`. Construct it with `[element, element]`.",
        ),
        "Set" => (
            &["T"],
            "A collection of distinct elements of type `T`. Construct it with `Set [element, element]`.",
        ),
        "Map" => (
            &["K", "V"],
            "A mapping from keys of type `K` to values of type `V`. Construct it with `[key: value]`.",
        ),
        "IndexMap" => (
            &["K", "V"],
            "An insertion-ordered mapping from keys of type `K` to values of type `V`. Construct it with `IndexMap [key: value]`.",
        ),
        "Entry" => (
            &["K", "V"],
            "A key-value pair with fields `key: K` and `value: V`. Used as input to `FromEntries` implementations.",
        ),
        "Option" => (&["T"], "An optional value of type `T`."),
        "Result" => (
            &["T", "E"],
            "Either a successful value of type `T` or an error of type `E`.",
        ),
        "Any" => (&[], "A type intended to accept values of any type."),
        "Bool" => (&[], "The type of `true` and `false`."),
        "Byte" => (&[], "An alias of `UInt8`."),
        "Float" => (
            &[],
            "An alias of `Float64` and the default type for fractional and exponent-form literals.",
        ),
        "Float32" => (&[], "A 32-bit binary floating-point number."),
        "Float64" => (
            &[],
            "A 64-bit binary floating-point number. Also known as `Float`.",
        ),
        "Int" => (
            &[],
            "An alias of `Int64` and the default type for integer literals.",
        ),
        "Int64" => (&[], "A signed 64-bit integer. Also known as `Int`."),
        "Int8" | "Int16" | "Int32" | "Int128" => (
            &[],
            "A signed integer with the width given in bits by its type name.",
        ),
        "UInt" => (&[], "An alias of `UInt64`."),
        "UInt64" => (&[], "An unsigned 64-bit integer. Also known as `UInt`."),
        "UInt8" => (&[], "An unsigned 8-bit integer. Also known as `Byte`."),
        "UInt16" | "UInt32" | "UInt128" => (
            &[],
            "An unsigned integer with the width given in bits by its type name.",
        ),
        "Never" => (
            &[],
            "The type of an expression that does not produce a value because control never returns normally.",
        ),
        "Path" => (&[], "A path used to identify a file or other resource."),
        "String" => (
            &[],
            "The type of double-quoted string literals. Strings accept Unicode characters and escapes.",
        ),
        "Text" => (
            &[],
            "A built-in name reserved for text. Quoted literals have type `String`.",
        ),
        "Unit" => (&[], "The result type of a block with no final expression."),
        _ => return None,
    };
    Some(BuiltinTypeInfo {
        parameters,
        description,
    })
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

pub(super) fn type_arity(name: &str) -> Option<usize> {
    let arity = builtin_type_info(name)?.parameters.len();
    (arity != 0).then_some(arity)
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
