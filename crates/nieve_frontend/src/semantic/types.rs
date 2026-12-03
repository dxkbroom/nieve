use nieve_base::Name;

use super::def_key::ItemKey;
use std::{
    fmt::{self, Display},
    sync::Arc,
};

/// A compiler-provided type, identified by the hook in its `#[compiler::primitive("...")]` attribute.
///
/// Identity does not depend on the name a declaration or import uses, so aliases such as `Int` and
/// `Int64` produce the same type and source declarations can never be mistaken for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Primitive {
    Int8,
    Int16,
    Int32,
    Int64,
    Int128,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    UInt128,
    Float32,
    Float64,
    List,
    Set,
    Map,
    IndexMap,
    Entry,
    Option,
    Result,
    Any,
    Bool,
    Never,
    Path,
    String,
    Text,
    Unit,
}

impl Primitive {
    pub(crate) const ALL: &[Self] = &[
        Self::Int8,
        Self::Int16,
        Self::Int32,
        Self::Int64,
        Self::Int128,
        Self::UInt8,
        Self::UInt16,
        Self::UInt32,
        Self::UInt64,
        Self::UInt128,
        Self::Float32,
        Self::Float64,
        Self::List,
        Self::Set,
        Self::Map,
        Self::IndexMap,
        Self::Entry,
        Self::Option,
        Self::Result,
        Self::Any,
        Self::Bool,
        Self::Never,
        Self::Path,
        Self::String,
        Self::Text,
        Self::Unit,
    ];

    /// Look up the primitive named by a `compiler::primitive` hook.
    pub(crate) fn from_hook(hook: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|primitive| primitive.hook() == hook)
    }

    pub(crate) fn hook(self) -> &'static str {
        match self {
            Self::Int8 => "int8",
            Self::Int16 => "int16",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Int128 => "int128",
            Self::UInt8 => "uint8",
            Self::UInt16 => "uint16",
            Self::UInt32 => "uint32",
            Self::UInt64 => "uint64",
            Self::UInt128 => "uint128",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
            Self::List => "list",
            Self::Set => "set",
            Self::Map => "map",
            Self::IndexMap => "index_map",
            Self::Entry => "entry",
            Self::Option => "option",
            Self::Result => "result",
            Self::Any => "any",
            Self::Bool => "bool",
            Self::Never => "never",
            Self::Path => "path",
            Self::String => "string",
            Self::Text => "text",
            Self::Unit => "unit",
        }
    }

    /// The name diagnostics and hovers show, matching the bundled `compiler::display` attribute.
    pub(crate) fn display(self) -> &'static str {
        match self {
            Self::Int8 => "Int8",
            Self::Int16 => "Int16",
            Self::Int32 => "Int32",
            Self::Int64 => "Int",
            Self::Int128 => "Int128",
            Self::UInt8 => "UInt8",
            Self::UInt16 => "UInt16",
            Self::UInt32 => "UInt32",
            Self::UInt64 => "UInt",
            Self::UInt128 => "UInt128",
            Self::Float32 => "Float32",
            Self::Float64 => "Float",
            Self::List => "List",
            Self::Set => "Set",
            Self::Map => "Map",
            Self::IndexMap => "IndexMap",
            Self::Entry => "Entry",
            Self::Option => "Option",
            Self::Result => "Result",
            Self::Any => "Any",
            Self::Bool => "Bool",
            Self::Never => "Never",
            Self::Path => "Path",
            Self::String => "String",
            Self::Text => "Text",
            Self::Unit => "Unit",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Type {
    Builtin(Primitive),
    Hole,
    Applied(Primitive, Arc<[Type]>),
    Struct {
        index: usize,
        /// The struct's owned identity; always agrees with `index` within one analysis.
        key: ItemKey,
        name: Name,
    },
    Parameter {
        function: usize,
        index: usize,
        name: Name,
    },
}

impl Type {
    pub(super) fn substitute(&self, types: &[Option<Self>]) -> Option<Self> {
        match self {
            Self::Builtin(_) | Self::Hole | Self::Struct { .. } => Some(self.clone()),
            Self::Parameter { index, .. } => types[*index].clone(),
            Self::Applied(name, args) => Some(Self::Applied(
                *name,
                args.iter()
                    .map(|ty| ty.substitute(types))
                    .collect::<Option<_>>()?,
            )),
        }
    }
}

impl Type {
    pub(super) fn partially_substitute(&self, types: &[Option<Self>]) -> Self {
        match self {
            Self::Parameter { index, .. } => types[*index].clone().unwrap_or(Self::Hole),
            Self::Applied(name, arguments) => Self::Applied(
                *name,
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

impl Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Applied(name, arguments) = self {
            write!(f, "{}<", name.display())?;
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{argument}")?;
            }
            return f.write_str(">");
        }
        f.write_str(match self {
            Self::Builtin(primitive) => primitive.display(),
            Self::Struct { name, .. } | Self::Parameter { name, .. } => name.as_str(),
            Self::Hole => "?",
            Self::Applied(..) => unreachable!(),
        })
    }
}
