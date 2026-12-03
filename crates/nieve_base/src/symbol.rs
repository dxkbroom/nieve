//! Interned strings for identifiers.
//!
//! [`Symbol`] mirrors rust-analyzer's `intern::Symbol`: a cheap, `Copy` handle that compares in
//! O(1) and hashes by content. The table is append-only and shared by every analysis in the
//! process. Each distinct spelling is stored exactly once and lives until the process exits.
//!
//! The public surface (`intern`, `as_str`, `Eq`, `Hash`, `Ord`, `Display`) deliberately avoids
//! exposing the storage, so the table can later move into a `#[salsa::interned]` struct. At that
//! point `as_str()` gains a database argument and nothing else about call sites changes.

use std::{
    borrow::Borrow,
    cmp::Ordering,
    collections::HashSet,
    fmt,
    hash::{Hash, Hasher},
    sync::{Mutex, OnceLock},
};

/// An interned string. Two symbols are equal exactly when their text is equal.
#[derive(Clone, Copy)]
pub struct Symbol(&'static str);

fn table() -> &'static Mutex<HashSet<&'static str>> {
    static TABLE: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    TABLE.get_or_init(Default::default)
}

impl Symbol {
    /// Intern `text`, returning the one symbol for that spelling.
    pub fn intern(text: &str) -> Self {
        let mut table = table()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(&interned) = table.get(text) {
            return Self(interned);
        }
        let interned: &'static str = Box::leak(text.into());
        table.insert(interned);
        Self(interned)
    }

    /// The interned text.
    pub fn as_str(&self) -> &str {
        self.0
    }
}

impl PartialEq for Symbol {
    fn eq(&self, other: &Self) -> bool {
        // Interning makes pointer equality and text equality coincide.
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Symbol {}

impl Hash for Symbol {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Hash the text, not the address, so `Borrow<str>` lookups work and iteration order of
        // hashed collections never depends on allocation addresses.
        self.0.hash(state);
    }
}

impl PartialOrd for Symbol {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Symbol {
    /// Lexical order, so sorted output never depends on interning order.
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(other.0)
    }
}

impl Borrow<str> for Symbol {
    fn borrow(&self) -> &str {
        self.0
    }
}

impl fmt::Debug for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0, f)
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::Symbol;

    #[test]
    fn interning_the_same_text_yields_the_same_symbol() {
        let first = Symbol::intern("resize");
        let owned = String::from("resize");
        let second = Symbol::intern(&owned);
        assert_eq!(first, second);
        assert!(std::ptr::eq(first.as_str(), second.as_str()));
        assert_ne!(first, Symbol::intern("Resize"));
    }

    #[test]
    fn symbols_order_by_text_and_look_up_by_str() {
        let mut symbols = [Symbol::intern("zeta"), Symbol::intern("alpha")];
        symbols.sort();
        assert_eq!(symbols.map(|symbol| symbol.to_string()), ["alpha", "zeta"]);
        let map = HashMap::from([(Symbol::intern("width"), 1)]);
        assert_eq!(map.get("width"), Some(&1));
    }

    #[test]
    fn interning_is_thread_safe() {
        let handles: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| Symbol::intern("shared across threads")))
            .collect();
        let symbols: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert!(symbols.windows(2).all(|pair| pair[0] == pair[1]));
    }
}
