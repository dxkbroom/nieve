//! Source text that analysis may slice for signature strings.
//!
//! The one-pass analyzer reads whole files. Package-scope queries only see a file's items
//! without their bodies, in position-independent coordinates, so their text is a set of
//! pieces keyed by those coordinates.

use std::ops::Range;

use crate::ast::SourceFile;

/// One analysis input: a file's AST and the text its spans point into.
pub(crate) type Input<'a> = (&'a SourceFile, SourceText<'a>);

#[derive(Clone, Copy, Debug)]
pub(crate) enum SourceText<'a> {
    /// A whole file.
    Plain(&'a str),
    /// Disjoint pieces of text, sorted by start position.
    Pieces(&'a [(usize, String)]),
}

impl<'a> SourceText<'a> {
    /// The text in `range`, if it lies within one piece.
    pub(crate) fn get(self, range: Range<usize>) -> Option<&'a str> {
        match self {
            Self::Plain(text) => text.get(range),
            Self::Pieces(pieces) => {
                let (start, text) = piece(pieces, range.start)?;
                text.get(range.start - start..range.end.checked_sub(start)?)
            }
        }
    }

    /// The text from `start` to the end of its piece.
    pub(crate) fn tail(self, start: usize) -> Option<&'a str> {
        match self {
            Self::Plain(text) => text.get(start..),
            Self::Pieces(pieces) => {
                let (piece_start, text) = piece(pieces, start)?;
                text.get(start - piece_start..)
            }
        }
    }
}

fn piece(pieces: &[(usize, String)], position: usize) -> Option<(usize, &str)> {
    let index = pieces.partition_point(|(start, _)| *start <= position);
    let (start, text) = pieces.get(index.checked_sub(1)?)?;
    (position <= start + text.len()).then_some((*start, text.as_str()))
}
