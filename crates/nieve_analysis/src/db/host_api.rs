//! Format evaluated operands for runtime assertion diagnostics.

use crate::eval::{self, Value};

pub use nieve_ir::execution::{AssertionReport, Host, RunError, RunLimits, RunValue};

/// Render an already-evaluated operand through the language's debug formatter.
pub fn runtime_debug(value: &RunValue) -> String {
    from_run_value(value).map_or_else(
        || value.to_string(),
        |value| eval::format::debug_value(&value, false),
    )
}

/// Prepare equality diagnostics for values that have already been executed by the VM.
pub fn runtime_equality_failure(
    actual: &RunValue,
    expected: &RunValue,
    want_equal: bool,
) -> Option<(String, String, String)> {
    let (left, right) = (from_run_value(actual), from_run_value(expected));
    let (Some(left), Some(right)) = (left, right) else {
        return ((actual == expected) != want_equal).then(|| {
            let detail = if want_equal {
                format!("- {actual}\n+ {expected}")
            } else {
                format!("both sides:\n  {actual}")
            };
            (actual.to_string(), expected.to_string(), detail)
        });
    };
    if (left == right) == want_equal {
        return None;
    }
    let pretty = eval::format::wants_line_diff(&left, &right);
    let actual_debug = eval::format::debug_value(&left, pretty);
    let expected_debug = eval::format::debug_value(&right, pretty);
    let detail = if want_equal {
        eval::format::equality_diff(&left, &right)
    } else {
        format!("both sides:\n  {actual_debug}")
    };
    Some((actual_debug, expected_debug, detail))
}

fn from_run_value(value: &RunValue) -> Option<Value> {
    Some(match value {
        RunValue::Unit => Value::Unit,
        RunValue::Bool(value) => Value::Boolean(*value),
        RunValue::Int(value) => Value::Integer {
            negative: *value < 0,
            magnitude: u128::from(value.unsigned_abs()),
        },
        RunValue::UInt(value) => Value::Integer {
            negative: false,
            magnitude: u128::from(*value),
        },
        RunValue::Char(value) => Value::Char(*value),
        RunValue::Bytes(value) => Value::Bytes(value.clone()),
        RunValue::Float(value) => Value::Float(value.to_bits()),
        RunValue::String(text) => Value::String(text.clone()),
        RunValue::List(items) => {
            Value::List(items.iter().map(from_run_value).collect::<Option<_>>()?)
        }
        RunValue::Map(entries) => Value::Map(
            entries
                .iter()
                .map(|(key, value)| Some((from_run_value(key)?, from_run_value(value)?)))
                .collect::<Option<_>>()?,
        ),
        RunValue::Variant { name, arguments } => Value::Variant {
            name: nieve_base::Name::new(name),
            arguments: arguments
                .iter()
                .map(|(label, value)| {
                    Some((
                        label.as_ref().map(|label| nieve_base::Name::new(label)),
                        from_run_value(value)?,
                    ))
                })
                .collect::<Option<_>>()?,
        },
        RunValue::Record { name, fields } => Value::Record {
            // Host values carry the record name without a definition identity.
            owner: crate::semantic::ItemKey::new(
                0,
                crate::semantic::ItemKind::Struct,
                nieve_base::Name::new(name),
                0,
            ),
            fields: fields
                .iter()
                .map(|(field, value)| Some((nieve_base::Name::new(field), from_run_value(value)?)))
                .collect::<Option<_>>()?,
        },
        RunValue::Other(_) => return None,
    })
}
