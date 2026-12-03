//! Identifier names, after rust-analyzer's `hir::Name`.

use std::{borrow::Borrow, fmt};

use crate::Symbol;

/// The name of a declaration, binding, label, module segment, or type as written in source.
///
/// Names are interned [`Symbol`]s: `Copy`, O(1) equality, content hashing and lexical ordering.
/// Raw syntax text that is not a name (literals, documentation) is kept as plain strings instead.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Name(Symbol);

impl Name {
    pub fn new(text: &str) -> Self {
        Self(Symbol::intern(text))
    }

    pub fn symbol(self) -> Symbol {
        self.0
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl From<Symbol> for Name {
    fn from(symbol: Symbol) -> Self {
        Self(symbol)
    }
}

impl PartialEq<str> for Name {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Name {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<Name> for str {
    fn eq(&self, other: &Name) -> bool {
        self == other.as_str()
    }
}

impl PartialEq<Name> for &str {
    fn eq(&self, other: &Name) -> bool {
        *self == other.as_str()
    }
}

impl Borrow<str> for Name {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::Name;

    #[test]
    fn names_compare_with_strings() {
        let name = Name::new("width");
        assert_eq!(name, "width");
        assert!("width" == name);
        assert_eq!(name.to_string(), "width");
        assert_eq!(format!("{name:?}"), "\"width\"");
    }
}
