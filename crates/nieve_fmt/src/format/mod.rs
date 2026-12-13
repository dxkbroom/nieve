//! Lower a CST into a [`Doc`] with attached comments.

mod declarations;
mod expressions;
mod literals;

use tree_sitter::Node;

use crate::comments::{Comment, CommentMap};
use crate::document::Doc;
use crate::options::{FormatOptions, ImportOrder, TrailingCommas};

pub(crate) struct FormatContext<'a, 'tree> {
    pub source: &'a str,
    pub options: &'a FormatOptions,
    pub comments: CommentMap<'tree>,
}

impl<'a, 'tree> FormatContext<'a, 'tree> {
    pub fn text(&self, node: Node<'tree>) -> &'a str {
        &self.source[node.byte_range()]
    }

    pub fn format_node(&mut self, node: Node<'tree>) -> Doc {
        if should_skip(node, self.source) {
            return self.verbatim(node);
        }

        let leading = self.comments.take_leading(node);
        let trailing = self.comments.take_trailing(node);
        let body = match node.kind() {
            "source_file" => self.format_source_file(node),
            "comment" => Doc::text(self.text(node)),
            "identifier" | "integer" | "float" | "boolean" | "unit" | "self"
            | "implicit_parameter" | "pipeline_topic" | "partial_hole" | "module_path"
            | "qualified_name" | "type_name" | "reserved_keyword" => {
                self.format_leaf_or_children(node)
            }
            "string" | "raw_string" | "byte_string" | "char" | "byte" => {
                literals::format_literal(self, node)
            }
            "interpolation" => literals::format_interpolation(self, node),
            "function_declaration"
            | "struct_declaration"
            | "enum_declaration"
            | "trait_declaration"
            | "impl_declaration"
            | "inherent_impl"
            | "type_declaration"
            | "const_declaration"
            | "operation_declaration"
            | "attribute_declaration"
            | "diagnostic_declaration"
            | "requirement_declaration"
            | "annotation"
            | "inner_annotation"
            | "parameter_list"
            | "parameter"
            | "struct_field"
            | "enum_variant"
            | "enum_field"
            | "trait_method"
            | "initializer_declaration"
            | "associated_type"
            | "associated_type_declaration"
            | "associated_effect"
            | "associated_effect_declaration" => declarations::format(self, node),
            "block"
            | "call_expression"
            | "argument_list"
            | "argument"
            | "lambda_expression"
            | "pipeline_expression"
            | "composition_expression"
            | "field_expression"
            | "field_construction"
            | "if_expression"
            | "match_expression"
            | "match_arm"
            | "for_statement"
            | "while_statement"
            | "defer_statement"
            | "defer_block"
            | "let_statement"
            | "assignment"
            | "expression_statement"
            | "collection"
            | "entry"
            | "typed_collection"
            | "typed_text"
            | "typed_literal"
            | "variant_shorthand"
            | "binary_expression"
            | "unary_expression"
            | "parenthesized_expression"
            | "return_expression"
            | "throw_expression"
            | "try_expression"
            | "break_expression"
            | "continue_expression"
            | "type_arguments"
            | "pattern"
            | "constructor_pattern"
            | "pattern_arguments"
            | "pattern_argument" => expressions::format(self, node),
            _ => self.format_children_default(node),
        };
        Doc::concat([
            self.format_comment_list(&leading, true),
            body,
            self.format_trailing_comments(&trailing),
        ])
    }

    pub fn format_source_file(&mut self, node: Node<'tree>) -> Doc {
        let dangling = self.comments.take_dangling(node);
        let mut parts = Vec::new();
        if !dangling.is_empty() {
            parts.push(self.format_comment_list(&dangling, true));
        }

        let children: Vec<_> = named_non_comment_children(node).collect();
        let (imports, rest) = split_leading_imports(&children);

        let imports = match self.options.import_order {
            ImportOrder::Sorted => sort_imports(imports, self.source),
            ImportOrder::Preserve => imports,
        };
        for (index, child) in imports.into_iter().enumerate() {
            if index > 0 {
                parts.push(Doc::HardLine);
            }
            parts.push(self.format_node(child));
        }
        if !rest.is_empty() {
            if !parts.is_empty() {
                parts.push(Doc::HardLine);
                parts.push(Doc::HardLine);
            }
            for (index, child) in rest.into_iter().enumerate() {
                if index > 0 {
                    parts.push(Doc::HardLine);
                    parts.push(Doc::HardLine);
                }
                parts.push(self.format_node(child));
            }
        }
        Doc::concat(parts)
    }

    pub fn verbatim(&mut self, node: Node<'tree>) -> Doc {
        // Still consume attached comments so they are not printed twice elsewhere.
        let _ = self.comments.take_leading(node);
        let _ = self.comments.take_trailing(node);
        let _ = self.comments.take_dangling(node);
        Doc::text(self.text(node).trim_end().to_owned())
    }

    pub fn format_token(&self, node: Node<'tree>) -> Doc {
        Doc::text(self.text(node))
    }

    pub fn format_leaf_or_children(&mut self, node: Node<'tree>) -> Doc {
        let children: Vec<_> = substantive_children(node).collect();
        if children.is_empty() {
            return Doc::text(self.text(node));
        }
        let mut parts = Vec::new();
        for (index, child) in children.iter().copied().enumerate() {
            if index > 0 {
                let previous = children[index - 1];
                let prev_text = self.text(previous);
                let text = self.text(child);
                if matches!(node.kind(), "module_path" | "qualified_name") {
                    // `a::b`
                } else if matches!(text, "|" | ",") || matches!(prev_text, "|" | ",") {
                    parts.push(Doc::space());
                } else if matches!(text, "<" | ">" | "(" | ")" | "::" | ".")
                    || matches!(prev_text, "<" | "(" | "::" | ".")
                    || child.kind() == "type_arguments"
                    || previous.kind() == "type_arguments"
                {
                    // glued type arguments / punctuation
                } else if child.is_named() && previous.is_named() {
                    parts.push(Doc::space());
                }
            }
            if child.is_named() {
                parts.push(self.format_node(child));
            } else {
                parts.push(self.format_token(child));
            }
        }
        Doc::concat(parts)
    }

    pub fn format_children_default(&mut self, node: Node<'tree>) -> Doc {
        let children: Vec<_> = substantive_children(node).collect();
        if children.is_empty() {
            if node.child_count() == 0 || !node.is_named() {
                return Doc::text(self.text(node));
            }
            let dangling = self.comments.take_dangling(node);
            if dangling.is_empty() && node.is_named() {
                // Named leaf (or only-comment container): keep the source text.
                return Doc::text(self.text(node));
            }
            return self.format_comment_list(&dangling, false);
        }
        let mut parts = Vec::new();
        for (index, child) in children.into_iter().enumerate() {
            if index > 0 {
                parts.push(separator_between(children_kind_hint(node), index));
            }
            if child.kind() == "comment" {
                parts.push(Doc::text(self.text(child)));
            } else if child.is_named() {
                parts.push(self.format_node(child));
            } else {
                parts.push(self.format_token(child));
            }
        }
        Doc::concat(parts)
    }

    pub fn format_comma_list(
        &mut self,
        open: &str,
        close: &str,
        items: &[Node<'tree>],
        dangling_owner: Node<'tree>,
        allow_trailing_comma: bool,
    ) -> Doc {
        let dangling = self.comments.take_dangling(dangling_owner);
        if items.is_empty() && dangling.is_empty() {
            return Doc::concat([Doc::text(open), Doc::text(close)]);
        }
        let mut inner = Vec::new();
        if !dangling.is_empty() {
            inner.push(self.format_comment_list(&dangling, true));
        }
        for (index, item) in items.iter().copied().enumerate() {
            if index > 0 {
                inner.push(Doc::text(","));
                inner.push(Doc::Line);
            }
            inner.push(self.format_node(item));
        }
        let trailing = match self.options.trailing_commas {
            TrailingCommas::Multiline if allow_trailing_comma && !items.is_empty() => {
                Doc::trailing_comma()
            }
            _ => Doc::Nil,
        };
        Doc::group(Doc::concat([
            Doc::text(open),
            Doc::indent(Doc::concat([Doc::SoftLine, Doc::concat(inner), trailing])),
            Doc::SoftLine,
            Doc::text(close),
        ]))
    }

    pub fn format_block_like(&mut self, node: Node<'tree>, open_index: usize) -> Doc {
        let children: Vec<_> = substantive_children(node).collect();
        let Some(open) = children.get(open_index).copied() else {
            return self.format_children_default(node);
        };
        let close = children.last().copied();
        let body: Vec<_> = children
            .iter()
            .copied()
            .enumerate()
            .filter(|(index, child)| {
                *index > open_index
                    && close.is_none_or(|close_node| child.start_byte() < close_node.start_byte())
                    && child.kind() != "}"
            })
            .map(|(_, child)| child)
            .collect();
        let dangling = self.comments.take_dangling(node);
        if body.is_empty() && dangling.is_empty() {
            return Doc::concat([self.format_token(open), Doc::text("}")]);
        }
        let mut inner = Vec::new();
        if !dangling.is_empty() {
            inner.push(self.format_comment_list(&dangling, true));
        }
        for (index, child) in body.into_iter().enumerate() {
            if index > 0 {
                inner.push(Doc::HardLine);
            }
            if child.is_named() {
                inner.push(self.format_node(child));
            } else {
                inner.push(self.format_token(child));
            }
        }
        Doc::concat([
            self.format_token(open),
            Doc::indent(Doc::concat([Doc::HardLine, Doc::concat(inner)])),
            Doc::HardLine,
            Doc::text("}"),
        ])
    }

    fn format_comment_list(&self, comments: &[Comment<'tree>], leading: bool) -> Doc {
        if comments.is_empty() {
            return Doc::Nil;
        }
        let mut parts = Vec::new();
        for (index, comment) in comments.iter().enumerate() {
            if index > 0 || leading {
                // Leading comments always start on their own line relative to the node.
            }
            if index > 0 {
                parts.push(Doc::HardLine);
            }
            parts.push(Doc::text(comment.text(self.source)));
            if leading {
                parts.push(Doc::HardLine);
            }
        }
        Doc::concat(parts)
    }

    fn format_trailing_comments(&self, comments: &[Comment<'tree>]) -> Doc {
        if comments.is_empty() {
            return Doc::Nil;
        }
        let mut parts = Vec::new();
        for comment in comments {
            parts.push(Doc::space());
            parts.push(Doc::text(comment.text(self.source)));
        }
        Doc::concat(parts)
    }
}

fn should_skip(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "annotation" || child.kind() == "inner_annotation" {
            let text = &source[child.byte_range()];
            if text.contains("fmt::skip") {
                return true;
            }
        }
    }
    false
}

pub(crate) fn named_non_comment_children<'tree>(
    node: Node<'tree>,
) -> impl Iterator<Item = Node<'tree>> {
    let mut cursor = node.walk();
    let children: Vec<_> = node
        .named_children(&mut cursor)
        .filter(|child| child.kind() != "comment")
        .collect();
    children.into_iter()
}

pub(crate) fn substantive_children<'tree>(node: Node<'tree>) -> impl Iterator<Item = Node<'tree>> {
    let mut cursor = node.walk();
    let children: Vec<_> = node
        .children(&mut cursor)
        .filter(|child| child.kind() != "comment" && !child.is_extra())
        .collect();
    children.into_iter()
}

fn children_kind_hint(node: Node<'_>) -> &str {
    node.kind()
}

fn separator_between(parent_kind: &str, _index: usize) -> Doc {
    match parent_kind {
        "module_path" | "qualified_name" | "type_name" => Doc::Nil,
        "effect_set" | "constraints" | "requires_clause" => Doc::Line,
        _ => Doc::space(),
    }
}

fn split_leading_imports<'tree>(children: &[Node<'tree>]) -> (Vec<Node<'tree>>, Vec<Node<'tree>>) {
    let mut imports = Vec::new();
    let mut rest = Vec::new();
    let mut in_imports = true;
    for child in children.iter().copied() {
        if in_imports && is_import_annotation(child) {
            imports.push(child);
        } else {
            in_imports = false;
            rest.push(child);
        }
    }
    (imports, rest)
}

fn is_import_annotation(node: Node<'_>) -> bool {
    node.kind() == "inner_annotation"
}

fn sort_imports<'tree>(mut imports: Vec<Node<'tree>>, source: &str) -> Vec<Node<'tree>> {
    imports.sort_by(|left, right| {
        import_sort_key(*left, source).cmp(&import_sort_key(*right, source))
    });
    imports
}

fn import_sort_key(node: Node<'_>, source: &str) -> (u8, String) {
    let text = &source[node.byte_range()];
    let path = import_module_path(text).unwrap_or_else(|| {
        text.trim_start_matches("#![")
            .trim_end_matches(']')
            .trim()
            .to_owned()
    });
    // `nv::` first, then the rest of `scope::import`, then other inner attributes.
    let rank = if text.contains("scope::import") && path.starts_with("nv::") {
        0
    } else if text.contains("scope::import") {
        1
    } else {
        2
    };
    (rank, path)
}

/// Best-effort module path inside `#![scope::import(path, ...)]`.
fn import_module_path(text: &str) -> Option<String> {
    let start = text.find("scope::import(")? + "scope::import(".len();
    let rest = &text[start..];
    let end = rest.find([',', ')'])?;
    Some(rest[..end].trim().to_owned())
}
