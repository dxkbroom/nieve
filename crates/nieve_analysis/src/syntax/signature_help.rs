use std::borrow::Cow;

use tree_sitter::Node;

use super::{call, contextual_call};
use crate::semantic::SemanticModel;

pub struct CallSignature<'a> {
    pub label: Cow<'a, str>,
    pub parameters: Vec<Cow<'a, str>>,
}

pub struct CallSignatureHelp<'a> {
    pub signatures: Vec<CallSignature<'a>>,
    pub active_parameter: Option<usize>,
}

pub(super) fn at<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    semantic: &SemanticModel,
    functions: &[call::Callable<'_, 'a>],
) -> Option<CallSignatureHelp<'a>> {
    if !source.is_char_boundary(offset) {
        return None;
    }
    if let Some(before) = offset.checked_sub(1)
        && root
            .descendant_for_byte_range(before, offset)
            .is_some_and(|node| matches!(node.kind(), "comment" | "doc_comment_line"))
    {
        return None;
    }

    let (callee, index, labels) = call::trailing_argument_context(root, offset)
        .or_else(|| call::argument_context(call::tokens_before(root, offset), source, offset))?;
    if call::is_local(semantic, source, callee) {
        return None;
    }
    if let Some(call) = semantic.call_at(callee.start_byte()) {
        let index = index + usize::from(call.implicit_receiver);
        let active_parameter = call.parameters.len().checked_sub(1).map(|last| {
            call.slots
                .get(index)
                .copied()
                .unwrap_or_else(|| index.min(last))
        });
        return Some(CallSignatureHelp {
            signatures: vec![CallSignature {
                label: call.signature.clone().into(),
                parameters: call.parameters.iter().cloned().map(Cow::Owned).collect(),
            }],
            active_parameter,
        });
    }
    if let Some(candidates) = contextual_call::candidates(semantic, source, callee) {
        let mut signatures = Vec::new();
        let mut active_parameter = None;
        for candidate in candidates {
            let slots = contextual_call::available_parameters(candidate, &labels[..index]);
            let active = labels[index]
                .and_then(|label| {
                    slots.iter().copied().find(|&slot| {
                        candidate.parameters[slot]
                            .label
                            .is_some_and(|name| name == label)
                    })
                })
                .or_else(|| slots.first().copied());
            if candidate.parameters.is_empty() || active.is_some() {
                active_parameter = active_parameter.or(active);
                signatures.push(CallSignature {
                    label: candidate.label.clone().into(),
                    parameters: candidate
                        .parameters
                        .iter()
                        .map(|p| p.signature.clone().into())
                        .collect(),
                });
            }
        }
        if !signatures.is_empty() {
            return Some(CallSignatureHelp {
                signatures,
                active_parameter,
            });
        }
    }
    let declarations = call::applicable_callees(functions, source, callee, index, &labels);
    if declarations.is_empty() {
        return None;
    }

    let mut signatures = Vec::new();
    for declaration in declarations {
        let source = declaration.source;
        let label = call::signature(declaration.node, source)?;
        let parameters = declaration.node.child_by_field_name("parameters")?;
        let mut cursor = parameters.walk();
        let parameters: Vec<_> = parameters
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "parameter")
            .map(|node| source.get(node.byte_range()).map(Cow::Borrowed))
            .collect::<Option<_>>()?;
        signatures.push(CallSignature {
            label: label.into(),
            parameters,
        });
    }
    let active_parameter = signatures
        .iter()
        .filter_map(|signature| signature.parameters.len().checked_sub(1))
        .min()
        .map(|last| index.min(last));
    Some(CallSignatureHelp {
        signatures,
        active_parameter,
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn filters_overloads_by_typed_argument_labels() {
        let cases = [
            "choose(right:¦",
            "choose(right: ¦)",
            "choose(right:¦)",
            "choose(right¦:)",
        ];
        for body in cases {
            let marked = format!(
                "function choose(left: Int) -> Int {{ left }}\n\
                 function choose(right: Int) -> Int {{ right }}\n\
                 function main() -> Int {{\n    {body}\n}}\n"
            );
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let analyzed = crate::test_support::Analyzed::source(&source);
            let help = analyzed.call_signature(offset).unwrap();
            assert_eq!(help.signatures.len(), 1, "{body}");
            assert!(help.signatures[0].label.contains("right:"), "{body}");
            assert!(!help.signatures[0].label.contains("left:"), "{body}");
        }
    }

    #[test]
    fn trailing_lambda_is_the_last_parameter() {
        let marked = indoc::indoc! {r#"
            function apply(_ action: function(_ value: Int) -> Int) -> Int {
                action(1)
            }
            function main() -> Int {
                apply { $0¦ }
            }
        "#};
        let offset = marked.find('¦').unwrap();
        let source = marked.replace('¦', "");
        let analyzed = crate::test_support::Analyzed::source(&source);
        let help = analyzed.call_signature(offset).unwrap();
        assert_eq!(help.active_parameter, Some(0));
        assert!(
            help.signatures
                .iter()
                .any(|signature| signature.label.contains("apply")),
            "{:?}",
            help.signatures
                .iter()
                .map(|signature| signature.label.as_ref())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn helps_enum_record_variant_fields() {
        let marked = indoc::indoc! {r#"
            enum Event {
                Moved { x: Int, y: Int },
            }
            function sample() -> Event {
                Event::Moved(x: 0, ¦)
            }
        "#};
        let offset = marked.find('¦').unwrap();
        let source = marked.replace('¦', "");
        let analyzed = crate::test_support::Analyzed::source(&source);
        let help = analyzed.call_signature(offset).unwrap();
        assert_eq!(help.signatures.len(), 1);
        assert_eq!(help.signatures[0].label, "Event::Moved(x: Int, y: Int)");
        assert_eq!(help.active_parameter, Some(1));
    }
}
