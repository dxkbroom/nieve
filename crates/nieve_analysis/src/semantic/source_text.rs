//! Source text that analysis may slice for signature strings.
//!
//! Package-scope queries see a file's items without their bodies, in position-independent
//! coordinates, so their text is a set of pieces keyed by those coordinates.

use std::ops::Range;

use crate::ast::SourceFile;

/// One analysis input: a file's AST and the text its spans point into.
pub(crate) type Input<'a> = (&'a SourceFile, SourceText<'a>);

/// Disjoint pieces of a file's text, sorted by start position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceText<'a>(pub(crate) &'a [(usize, String)]);

impl<'a> SourceText<'a> {
    /// The text in `range`, if it lies within one piece.
    pub(crate) fn get(self, range: Range<usize>) -> Option<&'a str> {
        let (start, text) = piece(self.0, range.start)?;
        text.get(range.start - start..range.end.checked_sub(start)?)
    }

    /// The text from `start` to the end of its piece.
    pub(crate) fn tail(self, start: usize) -> Option<&'a str> {
        let (piece_start, text) = piece(self.0, start)?;
        text.get(start - piece_start..)
    }
}

fn piece(pieces: &[(usize, String)], position: usize) -> Option<(usize, &str)> {
    let index = pieces.partition_point(|(start, _)| *start <= position);
    let (start, text) = pieces.get(index.checked_sub(1)?)?;
    (position <= start + text.len()).then_some((*start, text.as_str()))
}
