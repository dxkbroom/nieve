//! Wadler-style document IR emitted by formatters and consumed by the printer.

/// A document ready to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doc {
    /// Nothing.
    Nil,
    /// Literal text without newlines.
    Text(String),
    /// Sequence of documents.
    Concat(Vec<Doc>),
    /// Try to fit on one line; otherwise break every soft break inside.
    Group(Box<Doc>),
    /// Increase indent by one level for content when a break is taken.
    Indent(Box<Doc>),
    /// Empty when flat; newline + indent when broken.
    SoftLine,
    /// A space when flat; newline + indent when broken.
    Line,
    /// Always a newline + indent.
    HardLine,
    /// Choose `broken` or `flat` from the nearest enclosing group's mode.
    IfBreak { broken: Box<Doc>, flat: Box<Doc> },
}

impl Doc {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    pub fn space() -> Self {
        Self::Text(" ".into())
    }

    pub fn group(doc: impl Into<Doc>) -> Self {
        Self::Group(Box::new(doc.into()))
    }

    pub fn indent(doc: impl Into<Doc>) -> Self {
        Self::Indent(Box::new(doc.into()))
    }

    pub fn concat(parts: impl IntoIterator<Item = Doc>) -> Self {
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_nil()).collect();
        match parts.len() {
            0 => Self::Nil,
            1 => parts.into_iter().next().unwrap(),
            _ => Self::Concat(parts),
        }
    }

    pub fn join(separator: Doc, parts: impl IntoIterator<Item = Doc>) -> Self {
        let mut parts = parts.into_iter().filter(|part| !part.is_nil());
        let Some(first) = parts.next() else {
            return Self::Nil;
        };
        let mut out = vec![first];
        for part in parts {
            out.push(separator.clone());
            out.push(part);
        }
        Self::concat(out)
    }

    pub fn if_break(broken: impl Into<Doc>, flat: impl Into<Doc>) -> Self {
        Self::IfBreak {
            broken: Box::new(broken.into()),
            flat: Box::new(flat.into()),
        }
    }

    pub fn trailing_comma() -> Self {
        Self::if_break(Self::text(","), Self::Nil)
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }
}

impl From<String> for Doc {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for Doc {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}
