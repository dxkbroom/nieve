//! Item trees: each file's declarations in coordinates that edits inside bodies do not move.
//!
//! A position is stored relative to the end of the last callable body before it. Positions
//! before the first body keep their value; a position after the end of body `j` becomes
//! `(j + 1) * STRIDE + (position - end_j)`. An edit inside a body therefore changes only
//! positions inside that body, and the [`item_tree`] of a file, which leaves bodies out, stays
//! equal. Results computed in these coordinates are mapped back with [`VirtualFile::absolute`].

use std::ops::Range;

use crate::ast::{self, MapPositions as _};

use super::{Db, SourceFile, ast_file};

/// The distance between the coordinate ranges of two segments. Files are far smaller.
const STRIDE: usize = 1 << 32;

/// A file's AST in body-independent coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualFile {
    pub(crate) ast: ast::SourceFile,
    /// The absolute end of every callable body, in order.
    boundaries: Vec<usize>,
}

impl VirtualFile {
    fn new(mut ast: ast::SourceFile) -> Self {
        let bodies = body_ranges(&ast);
        let ordered = bodies.windows(2).all(|pair| pair[0].end <= pair[1].start);
        let boundaries = if ordered && usize::BITS > 32 {
            bodies.iter().map(|body| body.end).collect()
        } else {
            Vec::new()
        };
        ast.map_positions(&mut |position| relative(&boundaries, position));
        Self { ast, boundaries }
    }

    /// The body-independent coordinate of an absolute position.
    pub(crate) fn relative(&self, position: usize) -> usize {
        relative(&self.boundaries, position)
    }

    /// The absolute position of a body-independent coordinate.
    pub(crate) fn absolute(&self, position: usize) -> usize {
        match position / STRIDE {
            0 => position,
            segment => self.boundaries[segment - 1] + position % STRIDE,
        }
    }
}

fn relative(boundaries: &[usize], position: usize) -> usize {
    match boundaries.partition_point(|&end| end <= position) {
        0 => position,
        segment => segment * STRIDE + (position - boundaries[segment - 1]),
    }
}

/// A file's declarations without callable bodies, and the source text outside those bodies,
/// both in body-independent coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTree {
    pub(crate) ast: ast::SourceFile,
    pub(crate) text: Vec<(usize, String)>,
}

/// The AST of `file` in body-independent coordinates.
#[salsa::tracked(returns(ref))]
pub fn virtual_file(db: &dyn Db, file: SourceFile) -> VirtualFile {
    VirtualFile::new(ast_file(db, file).clone())
}

/// The declarations of `file` with every callable body left empty. Editing inside a body leaves
/// it equal, so queries over item trees are not re-run.
#[salsa::tracked(returns(ref))]
pub fn item_tree(db: &dyn Db, file: SourceFile) -> ItemTree {
    let text = file.text(db);
    let absolute = ast_file(db, file);
    let mut starts = vec![0];
    starts.extend(virtual_file(db, file).boundaries.iter().copied());
    let mut ends: Vec<_> = body_ranges(absolute)
        .into_iter()
        .map(|body| body.start)
        .take(starts.len() - 1)
        .collect();
    ends.push(text.len());
    let virtual_file = virtual_file(db, file);
    let pieces = starts
        .iter()
        .zip(&ends)
        .map(|(&start, &end)| {
            let piece = text.get(start..end.max(start)).unwrap_or_default();
            (virtual_file.relative(start), piece.to_owned())
        })
        .collect();
    let mut ast = virtual_file.ast.clone();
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
    use super::VirtualFile;
    use crate::parse;
    use indoc::indoc;

    fn virtual_file(text: &str) -> VirtualFile {
        VirtualFile::new(parse(text).unwrap().ast(text))
    }

    #[test]
    fn positions_round_trip() {
        let text = indoc! {r#"
            function a() -> Int { 1 }
            function b() -> Int { 2 }
        "#};
        let file = virtual_file(text);
        for position in 0..=text.len() {
            assert_eq!(file.absolute(file.relative(position)), position);
        }
    }

    #[test]
    fn a_body_edit_keeps_later_positions() {
        let before = virtual_file(indoc! {r#"
            function a() -> Int { 1 }
            function b() -> Int { 2 }
        "#});
        let after = virtual_file(indoc! {r#"
            function a() -> Int { 1 + 41 }
            function b() -> Int { 2 }
        "#});
        assert_eq!(before.ast.functions[1], after.ast.functions[1]);
        assert_ne!(before.ast.functions[0], after.ast.functions[0]);
    }
}
