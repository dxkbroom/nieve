use std::fmt::{self, Display};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Type<'a> {
    Builtin(&'a str),
    Struct {
        index: usize,
        name: &'a str,
    },
    Parameter {
        function: usize,
        index: usize,
        name: &'a str,
    },
}

impl<'a> Type<'a> {
    pub(super) fn substitute(self, types: &[Option<Self>]) -> Option<Self> {
        match self {
            Self::Builtin(_) | Self::Struct { .. } => Some(self),
            Self::Parameter { index, .. } => types[index],
        }
    }
}

impl Display for Type<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Builtin(name) | Self::Struct { name, .. } | Self::Parameter { name, .. } => name,
        })
    }
}
