use nieve_base::Name;
use tree_sitter::Node;

use crate::semantic::model::{CallableSignature, SemanticModel};

pub(super) fn candidates<'s>(
    semantic: &'s SemanticModel,
    source: &str,
    mut callee: Node<'_>,
) -> Option<&'s [CallableSignature]> {
    if callee.kind() == "Self" {
        while callee.kind() != "struct_declaration" {
            callee = callee.parent()?;
        }
        callee = callee.child_by_field_name("name")?;
    }
    semantic
        .callable_signatures
        .get(source.get(callee.byte_range())?)
        .map(Vec::as_slice)
}

pub(super) fn available_parameters(
    signature: &CallableSignature,
    supplied: &[Option<&str>],
) -> Vec<usize> {
    let parameters = &signature.parameters;
    let mut used = Vec::new();
    let mut next = 0;
    for &label in supplied {
        let found = if signature.field_order {
            parameters
                .iter()
                .enumerate()
                .find(|(index, parameter)| {
                    parameter.label.as_ref().map(Name::as_str) == label && !used.contains(index)
                })
                .map(|(index, _)| index)
        } else {
            let mut remaining = parameters.iter().enumerate().skip(next);
            remaining
                .find_map(|(index, parameter)| {
                    if parameter.label == label.map(Name::new) {
                        Some(Some(index))
                    } else if label.is_none() || !parameter.has_default {
                        Some(None)
                    } else {
                        None
                    }
                })
                .flatten()
        };
        let Some(found) = found else {
            return Vec::new();
        };
        used.push(found);
        next = found + 1;
    }
    if signature.field_order {
        return (0..parameters.len())
            .filter(|index| !used.contains(index))
            .collect();
    }
    let mut available = Vec::new();
    for (index, parameter) in parameters.iter().enumerate().skip(next) {
        available.push(index);
        if !parameter.has_default {
            break;
        }
    }
    available
}
