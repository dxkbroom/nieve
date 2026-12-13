//! Declaration formatting: callables, types, attributes, and imports.

use tree_sitter::Node;

use super::{FormatContext, named_non_comment_children, substantive_children};
use crate::document::Doc;

pub(super) fn format<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    match node.kind() {
        "function_declaration" | "initializer_declaration" | "trait_method" => {
            format_callable(ctx, node)
        }
        "parameter_list" => format_parameter_list(ctx, node),
        "parameter" => format_parameter(ctx, node),
        "struct_declaration" | "enum_declaration" | "trait_declaration" | "impl_declaration"
        | "inherent_impl" => format_type_body(ctx, node),
        "enum_variant" => format_enum_variant(ctx, node),
        "struct_field" | "enum_field" => format_parameter(ctx, node),
        "annotation" | "inner_annotation" => format_annotation(ctx, node),
        "type_declaration"
        | "const_declaration"
        | "operation_declaration"
        | "attribute_declaration"
        | "diagnostic_declaration"
        | "requirement_declaration"
        | "associated_type"
        | "associated_type_declaration"
        | "associated_effect"
        | "associated_effect_declaration" => format_simple_declaration(ctx, node),
        _ => ctx.format_children_default(node),
    }
}

fn format_callable<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let children: Vec<_> = substantive_children(node).collect();
    let mut header = Vec::new();
    let mut clauses = Vec::new();
    let mut body = Doc::Nil;
    let mut seen_params = false;

    for (index, child) in children.iter().copied().enumerate() {
        let text = ctx.text(child);
        if child.kind() == "block" {
            body = Doc::concat([Doc::space(), ctx.format_node(child)]);
            continue;
        }
        if matches!(text, "throws" | "effects" | "requires" | "when")
            || matches!(
                child.kind(),
                "requires_clause" | "constraints" | "effect_specification"
            )
            || (seen_params
                && matches!(child.kind(), "type_name")
                && children
                    .get(index.wrapping_sub(1))
                    .is_some_and(|previous| matches!(ctx.text(*previous), "throws")))
        {
            if !clauses.is_empty() || matches!(text, "throws" | "effects" | "requires" | "when") {
                // clause keywords start a new soft-break unit
            }
            if matches!(text, "throws" | "effects" | "requires" | "when") {
                if !clauses.is_empty() || !header.is_empty() {
                    clauses.push(Doc::Line);
                }
                clauses.push(ctx.format_token(child));
                continue;
            }
            if !clauses.is_empty() {
                clauses.push(Doc::space());
            }
            if child.is_named() {
                clauses.push(ctx.format_node(child));
            } else {
                clauses.push(ctx.format_token(child));
            }
            continue;
        }

        if index > 0 {
            let previous = children[index - 1];
            if child.kind() == "annotation" || previous.kind() == "annotation" {
                header.push(Doc::HardLine);
            } else if matches!(
                child.kind(),
                "parameter_list" | "type_parameters" | "callable_parameters"
            ) || matches!(text, "(" | ")" | "<" | ">" | ";" | ",")
            {
                // glued
            } else {
                header.push(Doc::space());
            }
        }
        if child.kind() == "parameter_list" {
            seen_params = true;
        }
        if child.is_named() {
            header.push(ctx.format_node(child));
        } else {
            header.push(ctx.format_token(child));
        }
    }

    Doc::group(Doc::concat([
        Doc::concat(header),
        Doc::concat(clauses),
        body,
    ]))
}

fn format_parameter_list<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let params: Vec<_> = named_non_comment_children(node)
        .filter(|child| child.kind() == "parameter")
        .collect();
    // The grammar's `parameter_list` uses `commaList`, which rejects a trailing comma.
    ctx.format_comma_list("(", ")", &params, node, false)
}

fn format_parameter<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let mut parts = Vec::new();
    let mut pending_colon = false;
    let mut pending_eq = false;
    for child in substantive_children(node) {
        if !child.is_named() {
            match ctx.text(child) {
                ":" => pending_colon = true,
                "=" => pending_eq = true,
                other => {
                    if !parts.is_empty() {
                        parts.push(Doc::space());
                    }
                    parts.push(Doc::text(other));
                }
            }
            continue;
        }
        if child.kind() == "annotation" {
            if !parts.is_empty() {
                parts.push(Doc::space());
            }
            parts.push(ctx.format_node(child));
            continue;
        }
        if pending_colon {
            parts.push(Doc::text(":"));
            parts.push(Doc::space());
            pending_colon = false;
        } else if pending_eq {
            parts.push(Doc::space());
            parts.push(Doc::text("="));
            parts.push(Doc::space());
            pending_eq = false;
        } else if !parts.is_empty() {
            parts.push(Doc::space());
        }
        parts.push(ctx.format_node(child));
    }
    Doc::concat(parts)
}

fn format_type_body<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let children: Vec<_> = substantive_children(node).collect();
    let mut parts = Vec::new();
    let mut index = 0;
    while index < children.len() {
        let child = children[index];
        if child.kind() == "{" {
            let body_nodes: Vec<_> = children[index + 1..]
                .iter()
                .copied()
                .take_while(|child| child.kind() != "}")
                .filter(|child| child.kind() != ",")
                .collect();
            let dangling = ctx.comments.take_dangling(node);
            parts.push(Doc::space());
            if body_nodes.is_empty() && dangling.is_empty() {
                parts.push(Doc::text("{}"));
            } else {
                let mut inner = Vec::new();
                if !dangling.is_empty() {
                    inner.push(ctx.format_comment_list(&dangling, true));
                }
                for (body_index, body) in body_nodes.iter().copied().enumerate() {
                    if body_index > 0 {
                        inner.push(Doc::HardLine);
                    }
                    inner.push(ctx.format_node(body));
                    if needs_field_comma(node, body) {
                        inner.push(Doc::text(","));
                    }
                }
                parts.push(Doc::text("{"));
                parts.push(Doc::indent(Doc::concat([
                    Doc::HardLine,
                    Doc::concat(inner),
                ])));
                parts.push(Doc::HardLine);
                parts.push(Doc::text("}"));
            }
            break;
        }
        if index > 0 {
            if child.kind() == "annotation" {
                parts.push(Doc::HardLine);
            } else if matches!(ctx.text(child), "<" | "(") {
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
        index += 1;
    }
    Doc::concat(parts)
}

fn needs_field_comma(parent: Node<'_>, child: Node<'_>) -> bool {
    matches!(
        parent.kind(),
        "struct_declaration" | "enum_declaration" | "enum_variant"
    ) && matches!(child.kind(), "struct_field" | "enum_field" | "enum_variant")
}

fn format_enum_variant<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    let children: Vec<_> = substantive_children(node).collect();
    let mut parts = Vec::new();
    for (index, child) in children.iter().copied().enumerate() {
        if child.kind() == "(" {
            let fields: Vec<_> = children[index + 1..]
                .iter()
                .copied()
                .take_while(|child| child.kind() != ")")
                .filter(|child| child.is_named())
                .collect();
            parts.push(ctx.format_comma_list("(", ")", &fields, node, true));
            break;
        }
        if child.kind() == "{" {
            let fields: Vec<_> = children[index + 1..]
                .iter()
                .copied()
                .take_while(|child| child.kind() != "}")
                .filter(|child| child.kind() != ",")
                .collect();
            parts.push(Doc::space());
            parts.push(ctx.format_comma_list("{", "}", &fields, node, true));
            break;
        }
        if index > 0 && child.is_named() {
            parts.push(Doc::space());
        }
        if child.is_named() {
            parts.push(ctx.format_node(child));
        } else if child.kind() != "," {
            parts.push(ctx.format_token(child));
        }
    }
    Doc::concat(parts)
}

fn format_annotation<'a, 'tree>(ctx: &mut FormatContext<'a, 'tree>, node: Node<'tree>) -> Doc {
    // Keep `#[path(...)]` compact; argument lists still break through their own formatter.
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

fn format_simple_declaration<'a, 'tree>(
    ctx: &mut FormatContext<'a, 'tree>,
    node: Node<'tree>,
) -> Doc {
    let mut parts = Vec::new();
    for (index, child) in substantive_children(node).enumerate() {
        if !child.is_named() && matches!(ctx.text(child), "=" | ":") {
            parts.push(Doc::space());
            parts.push(ctx.format_token(child));
            parts.push(Doc::space());
            continue;
        }
        if !child.is_named() && ctx.text(child) == ";" {
            parts.push(ctx.format_token(child));
            continue;
        }
        if index > 0 {
            if child.kind() == "annotation" {
                parts.push(Doc::HardLine);
            } else if matches!(ctx.text(child), "<" | "(" | ",") {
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
