use std::fmt;

/// Identifies one source file within an analysis.
///
/// A `FileId` is an opaque handle. It stays valid for the analysis or session that produced it
/// and must not be compared across sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(u32);

impl FileId {
    /// Create an identifier from an index into an ordered file list.
    ///
    /// # Panics
    ///
    /// Panics when `index` does not fit in `u32`.
    pub fn new(index: usize) -> Self {
        Self(u32::try_from(index).expect("file index fits in u32"))
    }

    /// The position of this file in the ordered file list that produced it.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for FileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "file#{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::FileId;

    #[test]
    fn round_trips_its_index_and_orders_by_it() {
        assert_eq!(FileId::new(7).index(), 7);
        assert!(FileId::new(1) < FileId::new(2));
    }
}
