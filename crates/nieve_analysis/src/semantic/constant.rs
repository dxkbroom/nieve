//! Values of checked attribute arguments and compile-time expressions.

use nieve_base::Name;

use crate::ast::Expr;

use super::{DefKey, literals};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ConstValue {
    Integer {
        negative: bool,
        magnitude: u128,
    },
    Float(u64),
    IntegerLiteral(String),
    NumberLiteral(String),
    String(String),
    TextLiteral(String),
    CharLiteral(String),
    BytesLiteral(String),
    Char(char),
    Bytes(Vec<u8>),
    Resource(Name),
    CodeObject(String),
    FieldRef {
        owner: super::Type,
        variant: Option<Name>,
        index: usize,
    },
    Boolean(bool),
    Unit,
    Constant(DefKey),
    Module(nieve_base::FileId),
    Type(DefKey),
    Callables(Vec<DefKey>),
    Parameter(DefKey),
    Negated(DefKey),
    TypeTest {
        parameter: DefKey,
        target: super::Type,
    },
    Diagnostic(crate::Code),
    Requirement(DefKey),
    Variant {
        name: Name,
        arguments: Vec<(Option<Name>, ConstValue)>,
    },
    TypedVariant {
        owner: super::ItemKey,
        name: Name,
        arguments: Vec<(Option<Name>, ConstValue)>,
    },
    Record {
        owner: super::ItemKey,
        fields: Vec<(Name, ConstValue)>,
    },
    List(Vec<ConstValue>),
    Map(Vec<(ConstValue, ConstValue)>),
}

impl ConstValue {
    /// A path relative to this value, built only when a member cannot be emitted.
    pub(super) fn non_materializable_member(&self) -> Option<String> {
        match self {
            Self::Record { fields, .. } => fields.iter().find_map(|(name, value)| {
                value
                    .non_materializable_member()
                    .map(|path| format!(".{name}{path}"))
            }),
            Self::List(items) => items.iter().enumerate().find_map(|(index, value)| {
                value
                    .non_materializable_member()
                    .map(|path| format!("[{index}]{path}"))
            }),
            Self::Map(items) => items.iter().enumerate().find_map(|(index, (key, value))| {
                key.non_materializable_member()
                    .map(|path| format!("[{index}].key{path}"))
                    .or_else(|| {
                        value
                            .non_materializable_member()
                            .map(|path| format!("[{index}].value{path}"))
                    })
            }),
            Self::Variant { arguments, .. } | Self::TypedVariant { arguments, .. } => arguments
                .iter()
                .enumerate()
                .find_map(|(index, (label, value))| {
                    value.non_materializable_member().map(|path| match label {
                        Some(name) => format!(".{name}{path}"),
                        None => format!("[{index}]{path}"),
                    })
                }),
            Self::Unit
            | Self::Boolean(_)
            | Self::Float(_)
            | Self::String(_)
            | Self::Char(_)
            | Self::Bytes(_) => None,
            Self::Integer {
                negative,
                magnitude,
            } if crate::eval::runtime_integer_fits(*negative, *magnitude) => None,
            _ => Some(String::new()),
        }
    }

    pub(super) fn contains_constant(&self) -> bool {
        match self {
            Self::Constant(_) => true,
            Self::List(values) => values.iter().any(Self::contains_constant),
            Self::Map(values) => values
                .iter()
                .any(|(key, value)| key.contains_constant() || value.contains_constant()),
            Self::Variant { arguments, .. } | Self::TypedVariant { arguments, .. } => {
                arguments.iter().any(|(_, value)| value.contains_constant())
            }
            Self::Record { fields, .. } => {
                fields.iter().any(|(_, value)| value.contains_constant())
            }
            _ => false,
        }
    }

    /// Return the first subexpression that cannot be represented as a constant.
    pub(super) fn read<'a>(
        expression: &'a Expr,
        constant: &impl Fn(Name) -> Option<DefKey>,
    ) -> Result<Self, &'a Expr> {
        Ok(match expression {
            Expr::Integer(literal) => {
                let (negative, magnitude) =
                    literals::integer_value(&literal.text).ok_or(expression)?;
                Self::Integer {
                    negative: negative && magnitude != 0,
                    magnitude,
                }
            }
            Expr::Float(literal) => {
                let value = literal
                    .text
                    .replace('_', "")
                    .parse::<f64>()
                    .map_err(|_| expression)?;
                Self::Float(value.to_bits())
            }
            Expr::Boolean(value) => Self::Boolean(value.text == "true"),
            Expr::Byte(literal) => match literals::decode(&literal.text) {
                Ok(literals::Decoded::Byte(byte)) => Self::Integer {
                    negative: false,
                    magnitude: u128::from(byte),
                },
                _ => return Err(expression),
            },
            Expr::Unit(_) => Self::Unit,
            Expr::Name(name) => Self::Constant(constant(name.text).ok_or(expression)?),
            Expr::VariantShorthand {
                name, arguments, ..
            } => Self::Variant {
                name: name.text,
                arguments: arguments
                    .iter()
                    .flatten()
                    .map(|argument| {
                        let value =
                            Self::read(argument.value.as_ref().ok_or(expression)?, constant)?;
                        Ok((argument.label.as_ref().map(|label| label.text), value))
                    })
                    .collect::<Result<_, _>>()?,
            },
            Expr::Collection {
                entries: true,
                items,
                ..
            } => Self::Map(
                items
                    .iter()
                    .map(|item| {
                        Ok((
                            Self::read(item.key.as_ref().ok_or(expression)?, constant)?,
                            Self::read(&item.value, constant)?,
                        ))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Collection {
                entries: false,
                items,
                ..
            } => Self::List(
                items
                    .iter()
                    .map(|item| Self::read(&item.value, constant))
                    .collect::<Result<_, _>>()?,
            ),
            _ => return Err(expression),
        })
    }
}
