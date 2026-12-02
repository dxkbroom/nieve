use std::{
    fmt::{self, Display},
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Type<'a> {
    Builtin(&'a str),
    Hole,
    Applied(&'a str, Arc<[Type<'a>]>),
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
    pub(super) fn substitute(&self, types: &[Option<Self>]) -> Option<Self> {
        match self {
            Self::Builtin(_) | Self::Hole | Self::Struct { .. } => Some(self.clone()),
            Self::Parameter { index, .. } => types[*index].clone(),
            Self::Applied(name, args) => Some(Self::Applied(
                name,
                args.iter()
                    .map(|ty| ty.substitute(types))
                    .collect::<Option<_>>()?,
            )),
        }
    }
}

impl<'a> Type<'a> {
    pub(super) fn partially_substitute(&self, types: &[Option<Self>]) -> Self {
        match self {
            Self::Parameter { index, .. } => types[*index].clone().unwrap_or(Self::Hole),
            Self::Applied(name, arguments) => Self::Applied(
                name,
                arguments
                    .iter()
                    .map(|ty| ty.partially_substitute(types))
                    .collect(),
            ),
            _ => self.clone(),
        }
    }

    pub(super) fn contains_hole(&self) -> bool {
        match self {
            Self::Hole => true,
            Self::Applied(_, args) => args.iter().any(Self::contains_hole),
            _ => false,
        }
    }
}

impl Display for Type<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Applied(name, arguments) = self {
            write!(f, "{name}<")?;
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{argument}")?;
            }
            return f.write_str(">");
        }
        f.write_str(match self {
            Self::Builtin(name) | Self::Struct { name, .. } | Self::Parameter { name, .. } => name,
            Self::Hole => "?",
            Self::Applied(..) => unreachable!(),
        })
    }
}
