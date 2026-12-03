//! Item trees and the mapping between item-relative and file coordinates.

use std::ops::Range;

use crate::{
    ast::{self, MapPositions as _},
    semantic::SourcePiece,
};

use super::{Db, SourceFile, ast_file};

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

    fn relative(&self, position: usize) -> usize {
        let segment = self.starts.partition_point(|&start| start <= position) - 1;
        segment.checked_shl(SHIFT).unwrap_or(0) + (position - self.starts[segment])
    }

    pub(crate) fn absolute(&self, position: usize) -> usize {
        let segment = position.checked_shr(SHIFT).unwrap_or(0);
        let relative = position ^ segment.checked_shl(SHIFT).unwrap_or(0);
        self.starts[segment] + relative
    }
}

/// The file-wide AST in segmented, item-relative coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualFile {
    pub(crate) ast: ast::SourceFile,
}

#[salsa::tracked(returns(ref))]
pub(crate) fn item_span_map(db: &dyn Db, file: SourceFile) -> ItemSpanMap {
    let root = file.parse(db).source().root();
    let starts = root
        .named_children(&mut root.walk())
        .filter(|node| !node.is_extra())
        .map(|node| node.start_byte())
        .collect();
    ItemSpanMap::new(starts, &body_ranges(ast_file(db, file)))
}

/// A file's declarations and source text outside callable bodies, in item-relative coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTree {
    pub(crate) ast: ast::SourceFile,
    pub(crate) text: Vec<SourcePiece>,
}

#[salsa::tracked(returns(ref))]
pub fn virtual_file(db: &dyn Db, file: SourceFile) -> VirtualFile {
    let mut ast = ast_file(db, file).clone();
    let spans = item_span_map(db, file);
    ast.map_positions(&mut |position| spans.relative(position));
    VirtualFile { ast }
}

/// The declarations of `file` with every callable body left empty. Editing inside a body leaves
/// it equal, so queries over item trees are not re-run.
#[salsa::tracked(returns(ref))]
pub fn item_tree(db: &dyn Db, file: SourceFile) -> ItemTree {
    let text = file.text(db);
    let absolute = ast_file(db, file);
    let spans = item_span_map(db, file);
    let bodies = if spans.starts.len() > 1 {
        body_ranges(absolute)
    } else {
        Vec::new()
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
    let mut ast = virtual_file(db, file).ast.clone();
    for_each_body(&mut ast, &mut |body| {
        let start = body.span.start;
        *body = ast::Block {
            span: start..start,
            statements: Vec::new(),
            tail: None,
            scope_end: start,
        };
    });
    ItemTree { ast, text: pieces }
}

/// The span of every callable body in source order.
fn body_ranges(ast: &ast::SourceFile) -> Vec<Range<usize>> {
    let mut ast = ast.clone();
    let mut ranges = Vec::new();
    for_each_body(&mut ast, &mut |body| ranges.push(body.span.clone()));
    ranges.sort_by_key(|range| (range.start, range.end));
    ranges
}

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
        );
    for function in functions {
        if let Some(body) = &mut function.body {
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
