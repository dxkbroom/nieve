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
    Number {
        target: Name,
        source: String,
    },
    String(String),
    TextLiteral(String),
    Markdown(String),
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
    Lint(&'static str),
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
            Expr::NumericLiteral { target, value, .. } => Self::Number {
                target: target.text,
                source: value.text.to_string(),
            },
            Expr::String(literal) => {
                Self::String(literals::string_value(&literal.text).ok_or(expression)?)
            }
            Expr::Markdown(literal) => {
                Self::Markdown(literals::string_value(&literal.text).ok_or(expression)?)
            }
            Expr::Boolean(value) => Self::Boolean(value.text == "true"),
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
