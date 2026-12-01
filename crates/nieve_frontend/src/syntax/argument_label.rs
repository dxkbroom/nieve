use tree_sitter::Node;

use super::call;
use super::symbol::{Completion, CompletionEdit};
use crate::semantic::SymbolKind;

pub(super) fn complete<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    prefix: &str,
    functions: &[Node<'_>],
    scope: Option<Node<'_>>,
) -> Option<Completion<'a>> {
    let start = offset - prefix.len();
    let mut tokens = call::tokens_before(root, start).peekable();
    if !matches!(tokens.peek()?.kind(), "(" | ",") {
        return None;
    }
    let (callee, index) = call::argument_slot(tokens)?;
    let parameters = call::callee_parameters(functions, scope, source, callee)?;
    let parameter = call::parameter_at(parameters, index)?;
    let name = source.get(call::external_label(parameter, source)?.byte_range())?;
    if !name.starts_with(prefix) {
        return None;
    }

    let end = offset
        + source[offset..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
    let replacement = if separator_follows(&source[end..]) {
        name.to_owned()
    } else {
        format!("{name}: ")
    };
    Some(Completion {
        name,
        signature: source.get(parameter.byte_range())?,
        kind: SymbolKind::ArgumentLabel,
        edit: Some(CompletionEdit {
            range: start..end,
            replacement,
        }),
    })
}

fn separator_follows(mut rest: &str) -> bool {
    loop {
        let next = rest.trim_start();
        let Some(comment) = next.strip_prefix("//") else {
            return next.starts_with(':');
        };
        let Some((_, after_comment)) = comment.split_once('\n') else {
            return false;
        };
        rest = after_comment;
    }
}

#[cfg(test)]
mod tests {
    use crate::{SymbolKind, parse};

    #[test]
    fn completes_labels_in_recovered_calls_without_changing_other_arguments() {
        let cases = [
            ("choose(¦", Some(("value", "value: ", ""))),
            ("choose(va¦", Some(("value", "value: ", "va"))),
            ("choose(va¦lue: 42)", Some(("value", "value", "value"))),
            (
                "choose(va¦lue // label\n    : 42)",
                Some(("value", "value", "value")),
            ),
            ("choose(va¦l, 42)", Some(("value", "value: ", "val"))),
            (
                "choose(value: choose(1, 2), la¦",
                Some(("last", "last: ", "la")),
            ),
            ("choose(value: choose(va¦", Some(("value", "value: ", "va"))),
            (
                "choose(// comment\n    va¦",
                Some(("value", "value: ", "va")),
            ),
            ("choose(value: va¦", None),
            ("choose(value: 1, last: 2, ¦", None),
            ("positional(¦", None),
            ("choose(// va¦", None),
        ];
        for (body, expected) in cases {
            let marked = format!(
                "function choose(value input: Int, last: Int) -> Int {{ input }}\n\
                 function positional(_ input: Int) -> Int {{ input }}\n\
                 function main() -> Int {{\n    {body}"
            );
            let offset = marked.find('¦').unwrap();
            let source = marked.replace('¦', "");
            let parsed = parse(&source).unwrap();
            let items = parsed.completions(&source, offset);
            let label = items
                .iter()
                .find(|item| matches!(item.kind, SymbolKind::ArgumentLabel));
            let actual = label.map(|item| {
                let edit = item.edit.as_ref().unwrap();
                (
                    item.name,
                    edit.replacement.as_str(),
                    &source[edit.range.clone()],
                )
            });
            assert_eq!(actual, expected, "{body}");
        }
    }
}
