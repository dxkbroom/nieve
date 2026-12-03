//! Source text that analysis may slice for signature strings.
//!
//! Package-scope queries see a file's items without their bodies, in position-independent
//! coordinates, so their text is a set of pieces keyed by those coordinates.

use std::ops::Range;

use crate::ast::SourceFile;

/// One analysis input: a file's AST and the text its spans point into.
pub(crate) type Input<'a> = (&'a SourceFile, SourceText<'a>);

/// A piece of body-free source. Its end may be encoded as the start of the next segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourcePiece {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// Disjoint pieces of a file's text, sorted by start position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceText<'a>(pub(crate) &'a [SourcePiece]);

impl<'a> SourceText<'a> {
    /// The text in `range`, if it lies within one piece.
    pub(crate) fn get(self, range: Range<usize>) -> Option<&'a str> {
        let piece = self.piece(range.start)?;
        let end = if range.end == piece.end {
            piece.text.len()
        } else {
            range.end.checked_sub(piece.start)?
        };
        piece.text.get(range.start - piece.start..end)
    }

    /// The text from `start` to the end of its piece.
    pub(crate) fn tail(self, start: usize) -> Option<&'a str> {
        let piece = self.piece(start)?;
        piece.text.get(start - piece.start..)
    }

    fn piece(self, position: usize) -> Option<&'a SourcePiece> {
        let index = self.0.partition_point(|piece| piece.start <= position);
        let piece = self.0.get(index.checked_sub(1)?)?;
        (position - piece.start <= piece.text.len()).then_some(piece)
    }
}
