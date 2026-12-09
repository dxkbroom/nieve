//! Item trees and the mapping between item-relative and file coordinates.

use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::Arc,
};

use salsa::{Durability, Setter};
use tree_sitter::Node;

use crate::{
    ast::{self, MapPositions as _},
    semantic::{NodePath, SourcePiece},
};

use super::{Db, Parse, SourceFile};

/// The identity of one top-level item while it is present in its file. The stored AST contains
/// only that item's syntax, so a positional shift leaves the input and its consumers unchanged.
#[salsa::input(debug)]
pub struct ItemId {
    #[returns(ref)]
    syntax: Option<Arc<ast::Item>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemLocation {
    pub(crate) id: ItemId,
    pub(crate) start: usize,
}

pub(crate) fn item_start(db: &dyn Db, file: SourceFile, item: ItemId) -> Option<usize> {
    item_starts(db, file).get(&item).copied()
}

/// Project positions by stable item identity. Insertions may move later items without replacing
/// their syntax inputs, so body queries must look up each item's current position.
#[salsa::tracked(returns(ref))]
fn item_starts(db: &dyn Db, file: SourceFile) -> HashMap<ItemId, usize> {
    file.items(db)
        .iter()
        .map(|location| (location.id, location.start))
        .collect()
}

#[salsa::tracked(returns(ref))]
pub fn item_ast(db: &dyn Db, item: ItemId) -> Option<Arc<ast::Item>> {
    item.syntax(db).clone()
}

pub(crate) fn new_items(
    db: &dyn Db,
    parse: &Parse,
    text: &str,
    durability: Durability,
) -> Vec<ItemLocation> {
    let root = parse.source().root();
    nodes(root, &mut root.walk())
        .map(|node| ItemLocation {
            id: ItemId::builder(ast::Item::from_node(node, text).map(Arc::new))
                .durability(durability)
                .new(db),
            start: node.start_byte(),
        })
        .collect()
}

/// Refresh the one item identified by an edit confined to a function body. A length change
/// moves the later locations without rewriting their syntax inputs.
pub(crate) fn update_function_item(
    db: &mut dyn Db,
    file: SourceFile,
    parse: &Parse,
    text: &str,
    start: usize,
) -> bool {
    let Ok(index) = file
        .items(db)
        .binary_search_by_key(&start, |item| item.start)
    else {
        return false;
    };
    let id = file.items(db)[index].id;
    if !matches!(id.syntax(db).as_deref(), Some(ast::Item::Function(_))) {
        return false;
    }
    let root = parse.source().root();
    let Some(mut node) = root.named_descendant_for_byte_range(start, start + 1) else {
        return false;
    };
    while let Some(parent) = node.parent() {
        if parent == root {
            break;
        }
        node = parent;
    }
    if node.kind() != "function_declaration" || node.start_byte() != start {
        return false;
    }
    let syntax = ast::Item::from_node(node, text).map(Arc::new);
    if id.syntax(db) != &syntax {
        id.set_syntax(db).to(syntax);
    }
    let delta = text.len() as isize - file.text(db).len() as isize;
    if delta != 0 {
        let mut items = file.items(db).clone();
        for location in &mut items[index + 1..] {
            location.start = location
                .start
                .checked_add_signed(delta)
                .expect("shifted item start");
        }
        file.set_items(db).to(items);
    }
    true
}

/// Refresh item inputs while both the old and new trees are available. A reused node has the
/// same shape. When tree-sitter had to build it again, compare its structure and bytes before
/// lowering. Neither the resulting AST nor the item input retains either tree.
pub(crate) fn update_items(
    db: &mut dyn Db,
    file: SourceFile,
    parse: &Parse,
    text: &str,
) -> Vec<ItemLocation> {
    let old_parse = file.parse(db).clone();
    let old_text = file.text(db).clone();
    let old_root = old_parse.source().root();
    let mut old_by_key = HashMap::<_, VecDeque<_>>::new();
    for (node, entry) in nodes(old_root, &mut old_root.walk()).zip(file.items(db)) {
        old_by_key
            .entry(item_key(node, &old_text))
            .or_default()
            .push_back((node, entry.id));
    }
    let root = parse.source().root();
    let locations = nodes(root, &mut root.walk())
        .map(|node| {
            let previous = old_by_key
                .get_mut(&item_key(node, text))
                .and_then(VecDeque::pop_front);
            let id = if let Some((old, id)) = previous {
                if !same_syntax(old, &old_text, node, text) {
                    let syntax = ast::Item::from_node(node, text).map(Arc::new);
                    if id.syntax(db) != &syntax {
                        id.set_syntax(db).to(syntax);
                    }
                }
                id
            } else {
                ItemId::new(db, ast::Item::from_node(node, text).map(Arc::new))
            };
            ItemLocation {
                id,
                start: node.start_byte(),
            }
        })
        .collect();
    for (_, removed) in old_by_key.into_values().flatten() {
        removed.set_syntax(db).to(None);
    }
    locations
}

fn nodes<'tree>(
    root: Node<'tree>,
    cursor: &mut tree_sitter::TreeCursor<'tree>,
) -> impl Iterator<Item = Node<'tree>> {
    root.named_children(cursor).filter(|node| !node.is_extra())
}

fn item_key<'text>(node: Node<'_>, text: &'text str) -> (u16, &'text str) {
    let name = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("operation"))
        .or_else(|| node.child_by_field_name("target"))
        .or_else(|| node.child_by_field_name("module"))
        .map_or("", |name| &text[name.byte_range()]);
    (node.kind_id(), name)
}

fn same_syntax(old: Node<'_>, old_text: &str, new: Node<'_>, new_text: &str) -> bool {
    old_text[old.byte_range()] == new_text[new.byte_range()]
        && (old.id() == new.id() || nieve_syntax::same_syntax_shape(old, new))
}

/// Each segment gets its own address range in the transitional file-wide AST. Bytes within a
/// segment are stored relative to its start. The segments at callable body ends keep the scope
/// representation stable even for items that contain several callable bodies.
const SHIFT: u32 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ItemSpanMap {
    starts: Vec<usize>,
}

impl ItemSpanMap {
    fn new(mut starts: Vec<usize>, bodies: &[Range<usize>]) -> Self {
        if usize::BITS <= SHIFT || bodies.windows(2).any(|pair| pair[0].end > pair[1].start) {
            return Self { starts: vec![0] };
        }
        starts.push(0);
        starts.extend(bodies.iter().map(|body| body.end));
        starts.sort_unstable();
        starts.dedup();
        Self { starts }
    }

    pub(crate) fn relative(&self, position: usize) -> usize {
        let segment = self.starts.partition_point(|&start| start <= position) - 1;
        segment.checked_shl(SHIFT).unwrap_or(0) + (position - self.starts[segment])
    }

    pub(crate) fn absolute(&self, position: usize) -> usize {
        let segment = position.checked_shr(SHIFT).unwrap_or(0);
        let relative = position ^ segment.checked_shl(SHIFT).unwrap_or(0);
        self.starts[segment] + relative
    }
}

#[salsa::tracked(returns(ref))]
pub(crate) fn item_span_map(db: &dyn Db, file: SourceFile) -> ItemSpanMap {
    let starts = file.items(db).iter().map(|item| item.start).collect();
    ItemSpanMap::new(starts, item_body_ranges(db, file))
}

#[salsa::tracked(returns(ref))]
fn item_body_ranges(db: &dyn Db, file: SourceFile) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for location in file.items(db) {
        let Some(item) = item_ast(db, location.id) else {
            continue;
        };
        let mut add_body = |body: &Option<ast::Block>| {
            if let Some(body) = body {
                ranges.push(location.start + body.span.start..location.start + body.span.end);
            }
        };
        let mut add = |function: &ast::Function| add_body(&function.body);
        match item.as_ref() {
            ast::Item::Attribute(item) => add_body(&item.body),
            ast::Item::Function(function) => add(function),
            ast::Item::Struct(item) => item.initializers.iter().for_each(add),
            ast::Item::CollectionImpl(item) => add(&item.constructor),
            ast::Item::OperationImpl(item) => item.functions.iter().for_each(add),
            ast::Item::InherentImpl(item) => item.functions.iter().for_each(add),
            ast::Item::TraitImpl(item) => item.functions.iter().for_each(add),
            _ => {}
        }
    }
    ranges
}

/// A file's declarations and source text outside callable bodies, in item-relative coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTree {
    pub(crate) ast: ast::SourceFile,
    pub(crate) text: Vec<SourcePiece>,
    functions: Vec<(usize, ItemId)>,
    attributes: Vec<ItemId>,
    structs: Vec<(usize, ItemId)>,
    collections: Vec<(usize, ItemId)>,
    operations: Vec<(usize, ItemId)>,
    inherent_impls: Vec<(usize, ItemId)>,
    traits: Vec<(usize, ItemId)>,
    trait_impls: Vec<(usize, ItemId)>,
}

impl ItemTree {
    pub(super) fn attribute_item(&self, name: nieve_base::Name, ordinal: usize) -> Option<ItemId> {
        self.ast
            .attributes
            .iter()
            .zip(&self.attributes)
            .filter(|(attribute, _)| attribute.name.text == name)
            .nth(ordinal)
            .map(|(_, &id)| id)
    }

    pub(crate) fn callable_item(&self, path: NodePath) -> Option<(usize, ItemId)> {
        match path {
            NodePath::Function(index) => self.functions.get(index),
            NodePath::Initializer { owner, .. } => self.structs.get(owner),
            NodePath::CollectionConstructor(index) => self.collections.get(index),
            NodePath::TraitMethod { declaration, .. } => self.traits.get(declaration),
            NodePath::TraitFunction { implementation, .. }
            | NodePath::Derived { implementation, .. } => self.trait_impls.get(implementation),
            NodePath::OperationFunction { implementation, .. } => {
                self.operations.get(implementation)
            }
            NodePath::InherentFunction { implementation, .. } => {
                self.inherent_impls.get(implementation)
            }
        }
        .copied()
    }
}

/// The declarations of `file` with every callable body left empty. Editing inside a body leaves
/// it equal, so queries over item trees are not re-run.
#[salsa::tracked(returns(ref))]
pub fn item_tree(db: &dyn Db, file: SourceFile) -> ItemTree {
    let spans = item_span_map(db, file);
    let mut tree = ItemTree {
        ast: ast::SourceFile::default(),
        text: scope_text(db, file).clone(),
        functions: Vec::new(),
        attributes: Vec::new(),
        structs: Vec::new(),
        collections: Vec::new(),
        operations: Vec::new(),
        inherent_impls: Vec::new(),
        traits: Vec::new(),
        trait_impls: Vec::new(),
    };
    for (index, location) in file.items(db).iter().enumerate() {
        let Some(mut header) = item_header(db, location.id).clone() else {
            continue;
        };
        let item = (index, location.id);
        match &header {
            ast::Item::Attribute(_) => tree.attributes.push(location.id),
            ast::Item::Function(_) => tree.functions.push(item),
            ast::Item::Struct(_) => tree.structs.push(item),
            ast::Item::CollectionImpl(_) => tree.collections.push(item),
            ast::Item::OperationImpl(_) => tree.operations.push(item),
            ast::Item::InherentImpl(_) => tree.inherent_impls.push(item),
            ast::Item::Trait(_) => tree.traits.push(item),
            ast::Item::TraitImpl(_) => tree.trait_impls.push(item),
            _ => {}
        }
        header.map_positions(&mut |position| spans.relative(location.start + position));
        tree.ast.push_item(header);
    }
    tree
}

/// Source fragments used for declarations and signatures. Compare them before rebuilding
/// the file's item tree so a body edit can reuse the assembled declarations.
#[salsa::tracked(returns(ref))]
fn scope_text(db: &dyn Db, file: SourceFile) -> Vec<SourcePiece> {
    let text = file.text(db);
    let spans = item_span_map(db, file);
    let bodies = if spans.starts.len() > 1 {
        item_body_ranges(db, file).as_slice()
    } else {
        &[]
    };
    let mut pieces = Vec::new();
    let mut next_body = 0;
    for (index, &start) in spans.starts.iter().enumerate() {
        while bodies.get(next_body).is_some_and(|body| body.end <= start) {
            next_body += 1;
        }
        let segment_end = spans.starts.get(index + 1).copied().unwrap_or(text.len());
        let end = bodies
            .get(next_body)
            .map_or(segment_end, |body| segment_end.min(body.start));
        pieces.push(SourcePiece {
            start: spans.relative(start),
            end: spans.relative(end),
            text: text[start..end].to_owned(),
        });
    }
    pieces
}

#[salsa::tracked(returns(ref))]
fn item_header(db: &dyn Db, id: ItemId) -> Option<ast::Item> {
    let mut header = (**item_ast(db, id).as_ref()?).clone();
    strip_bodies(&mut header);
    Some(header)
}

fn strip_bodies(item: &mut ast::Item) {
    match item {
        ast::Item::Attribute(item) => strip_block(&mut item.body),
        ast::Item::Function(function) => strip_body(function),
        ast::Item::Struct(item) => item.initializers.iter_mut().for_each(strip_body),
        ast::Item::CollectionImpl(item) => strip_body(&mut item.constructor),
        ast::Item::OperationImpl(item) => item.functions.iter_mut().for_each(strip_body),
        ast::Item::InherentImpl(item) => item.functions.iter_mut().for_each(strip_body),
        ast::Item::TraitImpl(item) => item.functions.iter_mut().for_each(strip_body),
        _ => {}
    }
}

fn strip_body(function: &mut ast::Function) {
    strip_block(&mut function.body);
}

fn strip_block(block: &mut Option<ast::Block>) {
    if let Some(body) = block {
        let start = body.span.start;
        *body = ast::Block {
            statement_annotations: Vec::new(),
            span: start..start,
            statements: Vec::new(),
            tail: None,
            scope_end: start,
        };
    }
}

/// The span of every callable body in source order.
#[cfg(test)]
fn body_ranges(ast: &ast::SourceFile) -> Vec<Range<usize>> {
    let mut ast = ast.clone();
    let mut ranges = Vec::new();
    for_each_body(&mut ast, &mut |body| ranges.push(body.span.clone()));
    ranges.sort_by_key(|range| (range.start, range.end));
    ranges
}

#[cfg(test)]
fn for_each_body(ast: &mut ast::SourceFile, visit: &mut dyn FnMut(&mut ast::Block)) {
    let functions = ast
        .functions
        .iter_mut()
        .chain(
            ast.structs
                .iter_mut()
                .flat_map(|item| item.initializers.iter_mut()),
        )
        .chain(
            ast.collection_impls
                .iter_mut()
                .map(|item| &mut item.constructor),
        )
        .chain(
            ast.operation_impls
                .iter_mut()
                .flat_map(|item| item.functions.iter_mut()),
        )
        .chain(
            ast.inherent_impls
                .iter_mut()
                .flat_map(|item| item.functions.iter_mut()),
        );
    let functions = functions.chain(
        ast.trait_impls
            .iter_mut()
            .flat_map(|item| item.functions.iter_mut()),
    );
    for function in functions {
        if let Some(body) = &mut function.body {
            visit(body);
        }
    }
    for attribute in &mut ast.attributes {
        if let Some(body) = &mut attribute.body {
            visit(body);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ItemSpanMap, ast};
    use crate::{ast::MapPositions as _, parse};
    use indoc::indoc;

    fn mapped(text: &str) -> (ItemSpanMap, ast::SourceFile) {
        let parsed = parse(text).unwrap();
        let root = parsed.root();
        let mut ast = parsed.ast(text);
        let starts = root
            .named_children(&mut root.walk())
            .map(|node| node.start_byte())
            .collect();
        let spans = ItemSpanMap::new(starts, &super::body_ranges(&ast));
        ast.map_positions(&mut |position| spans.relative(position));
        (spans, ast)
    }

    #[test]
    fn positions_round_trip() {
        let text = indoc! {r#"
            function a() -> Int { 1 }
            function b() -> Int { 2 }
        "#};
        let (spans, _) = mapped(text);
        for position in 0..=text.len() {
            assert_eq!(spans.absolute(spans.relative(position)), position);
        }
    }

    #[test]
    fn a_body_edit_keeps_later_positions() {
        let (_, before) = mapped(indoc! {r#"
            function a() -> Int { 1 }
            function b() -> Int { 2 }
        "#});
        let (_, after) = mapped(indoc! {r#"
            function a() -> Int { 1 + 41 }
            function b() -> Int { 2 }
        "#});
        assert_eq!(before.functions[1], after.functions[1]);
        assert_ne!(before.functions[0], after.functions[0]);
    }

    #[test]
    fn an_attribute_body_edit_keeps_its_header_positions() {
        let (_, mut before) = mapped(indoc! {r#"
            attribute sample<T>(_ value: T) -> T { value }
            function later() -> Int { 2 }
        "#});
        let (_, mut after) = mapped(indoc! {r#"
            attribute sample<T>(_ value: T) -> T {
                let local = value;
                local
            }
            function later() -> Int { 2 }
        "#});
        assert_ne!(before.attributes, after.attributes);
        super::strip_block(&mut before.attributes[0].body);
        super::strip_block(&mut after.attributes[0].body);
        assert_eq!(before.attributes, after.attributes);
        assert_eq!(before.functions, after.functions);
    }

    #[test]
    fn changing_an_earlier_bodyless_item_keeps_later_positions() {
        let (_, before) = mapped(indoc! {r#"
            const X: Int = 1;
            function later() -> Int { 2 }
        "#});
        let (_, after) = mapped(indoc! {r#"
            const X: Int = 123;
            function later() -> Int { 2 }
        "#});
        assert_eq!(before.functions[0], after.functions[0]);
    }
}
