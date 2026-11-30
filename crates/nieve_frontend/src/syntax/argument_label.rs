use tree_sitter::Node;

use super::symbol::{Completion, CompletionEdit, SymbolKind};

pub(super) fn complete<'a>(
    root: Node<'_>,
    source: &'a str,
    offset: usize,
    prefix: &str,
    functions: &[Node<'_>],
    scope: Option<Node<'_>>,
) -> Option<Completion<'a>> {
    let start = offset - prefix.len();
    let (callee, index) = argument_slot(root, start)?;
    let callee = source.get(callee.byte_range())?;
    if let Some(scope) = scope {
        let mut cursor = scope.walk();
        if scope
            .named_children(&mut cursor)
            .any(|parameter| field_text(parameter, "binding", source) == Some(callee))
        {
            return None;
        }
    }
    let mut declarations = functions
        .iter()
        .filter(|node| field_text(**node, "name", source) == Some(callee));
    let parameters = declarations.next()?.child_by_field_name("parameters")?;
    if declarations.next().is_some() {
        return None;
    }
    let mut cursor = parameters.walk();
    let parameter = parameters
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "parameter")
        .nth(index)?;
    let name = field_text(parameter, "external_label", source)
        .or_else(|| field_text(parameter, "binding", source))?;
    if name == "_" || !name.starts_with(prefix) {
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

fn field_text<'a>(node: Node<'_>, field: &str, source: &'a str) -> Option<&'a str> {
    let child = node.child_by_field_name(field)?;
    if child.is_missing() {
        return None;
    }
    source.get(child.byte_range())
}

fn argument_slot(root: Node<'_>, before: usize) -> Option<(Node<'_>, usize)> {
    // Recovery may put an unfinished call in an ERROR node. Its concrete
    // tokens still identify the callee and delimiters without a second parse.
    let mut tokens = tokens_before(root, before).peekable();
    if !matches!(tokens.peek()?.kind(), "(" | ",") {
        return None;
    }

    let mut depth = 0;
    let mut index = 0;
    while let Some(token) = tokens.next() {
        match token.kind() {
            "{" | "}" => return None,
            ")" => depth += 1,
            "(" if depth == 0 => {
                let callee = tokens.next()?;
                if callee.kind() != "identifier"
                    || tokens.next().is_some_and(|node| node.kind() == "function")
                {
                    return None;
                }
                return Some((callee, index));
            }
            "(" => depth -= 1,
            "," if depth == 0 => index += 1,
            _ => {}
        }
    }
    None
}

fn tokens_before(root: Node<'_>, before: usize) -> impl Iterator<Item = Node<'_>> {
    let mut pending = vec![root];
    std::iter::from_fn(move || {
        while let Some(node) = pending.pop() {
            if node.start_byte() >= before || node.is_missing() || node.kind() == "comment" {
                continue;
            }
            if node.child_count() == 0 {
                if node.end_byte() <= before {
                    return Some(node);
                }
            } else {
                let mut cursor = node.walk();
                pending.extend(node.children(&mut cursor));
            }
        }
        None
    })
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
