//! Expression and statement formatting: calls, pipelines, match, collections, holes.

use tree_sitter::Node;

use super::{FormatContext, named_non_comment_children, substantive_children};
use crate::document::Doc;

pub(super) fn format<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    match node.kind() {
        "block" | "defer_block" => ctx.format_block_like(node, 0),
        "call_expression" => format_call(ctx, node),
        "argument_list" => format_argument_list(ctx, node),
        "argument" => format_argument(ctx, node),
        "lambda_expression" => format_lambda(ctx, node),
        "pipeline_expression" => format_pipeline(ctx, node),
        "composition_expression" => format_composition(ctx, node),
        "field_expression" => format_field_expression(ctx, node),
        "collection" => format_collection(ctx, node),
        "entry" => format_entry(ctx, node),
        "if_expression" => format_if(ctx, node),
        "match_expression" => format_match(ctx, node),
        "match_arm" => format_match_arm(ctx, node),
        "for_statement" | "while_statement" | "defer_statement" => format_loopish(ctx, node),
        "let_statement" | "assignment" | "expression_statement" => format_statement(ctx, node),
        "variant_shorthand" | "constructor_pattern" => format_constructor_like(ctx, node),
        "type_arguments" => format_type_arguments(ctx, node),
        "pattern" | "pattern_argument" => format_pattern(ctx, node),
        "pattern_arguments" => format_pattern_arguments(ctx, node),
        "field_construction"
        | "typed_collection"
        | "typed_text"
        | "typed_literal"
        | "binary_expression"
        | "unary_expression"
        | "parenthesized_expression"
        | "return_expression"
        | "throw_expression"
        | "try_expression"
        | "break_expression"
        | "continue_expression" => ctx.format_children_default(node),
        _ => ctx.format_children_default(node),
    }
}

fn format_constructor_like<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    let mut parts = Vec::new();
    for child in substantive_children(node) {
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_type_arguments<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let args: Vec<_> = named_non_comment_children(node)
        .filter(|child| child.kind() == "type_name")
        .collect();
    ctx.format_comma_list("<", ">", &args, node, false)
}

fn format_pattern_arguments<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    let args: Vec<_> = named_non_comment_children(node)
        .filter(|child| child.kind() == "pattern_argument")
        .collect();
    ctx.format_comma_list("(", ")", &args, node, false)
}

fn format_pattern<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for (index, child) in substantive_children(node).enumerate() {
        if index > 0 {
            let text = ctx.text(child);
            if matches!(text, "(" | ")" | "{" | "}" | "," | "." | "::")
                || matches!(
                    child.kind(),
                    "argument_list"
                        | "type_arguments"
                        | "pattern_arguments"
                        | "constructor_pattern"
                        | "variant_shorthand"
                )
            {
                // glued
            } else {
                parts.push(Doc::space());
            }
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_call<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    let children: Vec<_> = substantive_children(node).collect();
    let chain_dots = children
        .iter()
        .filter(|child| ctx.text(**child) == ".")
        .count();
    for (index, child) in children.iter().copied().enumerate() {
        if child.kind() == "argument_list" {
            parts.push(ctx.format_node(child));
            continue;
        }
        if child.kind() == "lambda_expression" || child.kind() == "block" {
            // Trailing lambda / block stays on the call line with a leading space.
            parts.push(Doc::space());
            parts.push(ctx.format_node(child));
            continue;
        }
        if index > 0 {
            let text = ctx.text(child);
            if text == "." {
                // Break before `.` when the chain is long enough that the design prefers it.
                if chain_dots >= 3 {
                    parts.push(Doc::SoftLine);
                }
            } else if text == "::" {
                // keep tight
            } else if text == "(" {
                // start of inline args without argument_list node
            } else if !child.is_named() && matches!(text, ")" | "," | "<" | ">") {
                // punctuation
            } else if child.is_named() && ctx.text(children[index - 1]) == "." {
                // method name after `.`
            } else if child.kind() == "type_arguments" {
                // glued
            } else {
                parts.push(Doc::space());
            }
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::group(Doc::concat(parts))
}

fn format_argument_list<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let args: Vec<_> = named_non_comment_children(node)
        .filter(|child| child.kind() == "argument")
        .collect();
    ctx.format_comma_list("(", ")", &args, node, true)
}

fn format_argument<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    let mut pending_colon = false;
    for child in substantive_children(node) {
        if !child.is_named() {
            match ctx.text(child) {
                ":" => {
                    pending_colon = true;
                }
                other => {
                    if !parts.is_empty() {
                        parts.push(Doc::space());
                    }
                    parts.push(Doc::text(other));
                }
            }
            continue;
        }
        if pending_colon {
            parts.push(Doc::text(":"));
            parts.push(Doc::space());
            pending_colon = false;
        } else if !parts.is_empty() {
            parts.push(Doc::space());
        }
        parts.push(ctx.format_node(child));
    }
    Doc::concat(parts)
}

fn format_lambda<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    // `{ params in body }` / `{ body }` — keep `{` with the caller; break body when needed.
    let mut parts = Vec::new();
    let children: Vec<_> = substantive_children(node).collect();
    for (index, child) in children.iter().copied().enumerate() {
        if child.kind() == "{" {
            parts.push(Doc::text("{"));
            let body: Vec<_> = children[index + 1..]
                .iter()
                .copied()
                .take_while(|child| child.kind() != "}")
                .collect();
            if body.is_empty() {
                parts.push(Doc::text("}"));
                break;
            }
            let mut inner = Vec::new();
            for (body_index, item) in body.into_iter().enumerate() {
                if body_index > 0 {
                    if item.kind() == "in" || ctx.text(item) == "in" {
                        inner.push(Doc::space());
                    } else if matches!(
                        item.kind(),
                        "let_statement" | "expression_statement" | "block"
                    ) || item.kind().ends_with("_statement")
                    {
                        inner.push(Doc::HardLine);
                    } else {
                        inner.push(Doc::space());
                    }
                }
                if item.is_named() {
                    inner.push(ctx.format_node(item));
                } else {
                    inner.push(ctx.format_token(item));
                }
            }
            parts.push(Doc::group(Doc::concat([
                Doc::indent(Doc::concat([Doc::Line, Doc::concat(inner)])),
                Doc::Line,
                Doc::text("}"),
            ])));
            break;
        }
        if index > 0 {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_pipeline<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for child in substantive_children(node) {
        if ctx.text(child) == "|>" {
            parts.push(Doc::Line);
            parts.push(Doc::text("|>"));
            parts.push(Doc::space());
            continue;
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::group(Doc::concat(parts))
}

fn format_composition<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for child in substantive_children(node) {
        if ctx.text(child) == ">>" || ctx.text(child) == "<<" {
            parts.push(Doc::Line);
            parts.push(ctx.format_token(child));
            parts.push(Doc::space());
            continue;
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::group(Doc::concat(parts))
}

fn format_field_expression<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    let mut parts = Vec::new();
    for child in substantive_children(node) {
        if ctx.text(child) == "." {
            parts.push(Doc::SoftLine);
            parts.push(Doc::text("."));
            continue;
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::group(Doc::concat(parts))
}

fn format_collection<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let items: Vec<_> = named_non_comment_children(node)
        .filter(|child| child.kind() == "entry" || is_expressionish(*child))
        .collect();
    // Empty map `[:]` keeps the colon.
    let mut cursor = node.walk();
    let has_empty_map = node.children(&mut cursor).any(|child| {
        child.kind() == ":" || (!child.is_named() && ctx.text(child) == ":" && items.is_empty())
    });
    if items.is_empty() {
        if has_empty_map || node.child_by_field_name("empty_entries").is_some() {
            return Doc::text("[:]");
        }
        return Doc::text("[]");
    }
    ctx.format_comma_list("[", "]", &items, node, true)
}

fn is_expressionish(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "call_expression"
            | "pipeline_expression"
            | "composition_expression"
            | "field_expression"
            | "if_expression"
            | "match_expression"
            | "lambda_expression"
            | "collection"
            | "typed_collection"
            | "typed_text"
            | "typed_literal"
            | "variant_shorthand"
            | "binary_expression"
            | "unary_expression"
            | "parenthesized_expression"
            | "identifier"
            | "qualified_name"
            | "integer"
            | "float"
            | "string"
            | "raw_string"
            | "char"
            | "byte_string"
            | "byte"
            | "boolean"
            | "unit"
            | "self"
    ) || node.kind().ends_with("_expression")
}

fn format_entry<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let key = node.child_by_field_name("key");
    let value = node.child_by_field_name("value");
    match (key, value) {
        (Some(key), Some(value)) => Doc::concat([
            ctx.format_node(key),
            Doc::text(":"),
            Doc::space(),
            ctx.format_node(value),
        ]),
        _ => ctx.format_children_default(node),
    }
}

fn format_if<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for (index, child) in substantive_children(node).enumerate() {
        if index > 0 {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::group(Doc::concat(parts))
}

fn format_match<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    let children: Vec<_> = substantive_children(node).collect();
    for (index, child) in children.iter().copied().enumerate() {
        if child.kind() == "{" {
            let arms: Vec<_> = children[index + 1..]
                .iter()
                .copied()
                .take_while(|child| child.kind() != "}")
                .filter(|child| child.kind() != ",")
                .collect();
            parts.push(Doc::space());
            parts.push(Doc::text("{"));
            if !arms.is_empty() {
                let mut inner = Vec::new();
                for (arm_index, arm) in arms.into_iter().enumerate() {
                    if arm_index > 0 {
                        inner.push(Doc::HardLine);
                    }
                    inner.push(ctx.format_node(arm));
                    inner.push(Doc::trailing_comma());
                }
                parts.push(Doc::indent(Doc::concat([
                    Doc::HardLine,
                    Doc::concat(inner),
                ])));
                parts.push(Doc::HardLine);
            }
            parts.push(Doc::text("}"));
            break;
        }
        if index > 0 {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_match_arm<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for child in substantive_children(node) {
        if !child.is_named() && matches!(ctx.text(child), "->" | "if") {
            parts.push(Doc::space());
            parts.push(ctx.format_token(child));
            parts.push(Doc::space());
            continue;
        }
        if !parts.is_empty() {
            let needs_space = match parts.last() {
                Some(Doc::Text(text)) => !(text == "->" || text == "if" || text.ends_with(' ')),
                _ => true,
            };
            if needs_space {
                parts.push(Doc::space());
            }
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_loopish<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for (index, child) in substantive_children(node).enumerate() {
        if index > 0 {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_statement<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    for (index, child) in substantive_children(node).enumerate() {
        if !child.is_named() && ctx.text(child) == ";" {
            parts.push(Doc::text(";"));
            continue;
        }
        if !child.is_named() && matches!(ctx.text(child), "=" | ":") {
            parts.push(Doc::space());
            parts.push(ctx.format_token(child));
            parts.push(Doc::space());
            continue;
        }
        if index > 0 {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}
