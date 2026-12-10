//! Render materialized attribute arguments for editor signatures.

use std::fmt::{self, Write};

use nieve_base::Name;

use super::{DefKey, constant::ConstValue};

pub(super) fn write_application(
    out: &mut impl Write,
    name: &str,
    arguments: impl IntoIterator<Item = (Option<Name>, String)>,
) -> fmt::Result {
    write!(out, "#[{name}(")?;
    write_arguments(out, arguments)?;
    out.write_str(")] ")
}

fn write_arguments(
    out: &mut impl Write,
    arguments: impl IntoIterator<Item = (Option<Name>, String)>,
) -> fmt::Result {
    for (index, (label, value)) in arguments.into_iter().enumerate() {
        if index != 0 {
            out.write_str(", ")?;
        }
        if let Some(label) = label {
            write!(out, "{label}: ")?;
        }
        out.write_str(&value)?;
    }
    Ok(())
}

pub(super) struct Printer<'a> {
    pub(super) binding: &'a dyn Fn(DefKey) -> Option<Name>,
    pub(super) type_test: &'a str,
    pub(super) negation: &'a str,
}

impl Printer<'_> {
    pub(super) fn value(&self, value: &ConstValue) -> Option<String> {
        Some(match value {
            ConstValue::Unit => "()".into(),
            ConstValue::Boolean(value) => value.to_string(),
            ConstValue::Integer {
                negative,
                magnitude,
            } => format!("{}{magnitude}", if *negative { "-" } else { "" }),
            ConstValue::Float(bits) => f64::from_bits(*bits).to_string(),
            ConstValue::String(value) => format!("{value:?}"),
            ConstValue::Parameter(parameter) => (self.binding)(*parameter)?.to_string(),
            ConstValue::Negated(parameter) => {
                format!("{}({})", self.negation, (self.binding)(*parameter)?)
            }
            ConstValue::TypeTest { parameter, target } => format!(
                "{}<{target}>({})",
                self.type_test,
                (self.binding)(*parameter)?
            ),
            ConstValue::Variant { name, arguments }
            | ConstValue::TypedVariant {
                name, arguments, ..
            } => {
                let mut text = format!(".{name}");
                if !arguments.is_empty() {
                    let values = arguments
                        .iter()
                        .map(|(name, value)| Some((*name, self.value(value)?)))
                        .collect::<Option<Vec<_>>>()?;
                    text.push('(');
                    write_arguments(&mut text, values).ok()?;
                    text.push(')');
                }
                text
            }
            ConstValue::List(values) => {
                let values = values
                    .iter()
                    .map(|value| self.value(value))
                    .collect::<Option<Vec<_>>>()?;
                format!("[{}]", values.join(", "))
            }
            ConstValue::Record { owner, fields } => {
                let fields = fields
                    .iter()
                    .map(|(name, value)| Some((Some(*name), self.value(value)?)))
                    .collect::<Option<Vec<_>>>()?;
                let mut text = format!("{}(", owner.name);
                write_arguments(&mut text, fields).ok()?;
                text.push(')');
                text
            }
            _ => return None,
        })
    }
}
