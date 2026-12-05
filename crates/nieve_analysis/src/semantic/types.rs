use nieve_base::Name;

use super::{
    contracts::Contracts,
    def_key::{FunctionKey, ItemKey},
};
use std::{
    fmt::{self, Display},
    hash::{Hash, Hasher},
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
pub(crate) enum Type {
    Builtin(Primitive),
    Hole,
    Applied(Primitive, Arc<[Type]>),
    Struct(ItemKey),
    Enum(Arc<EnumType>),
    Parameter {
        function: Arc<FunctionKey>,
        index: usize,
        name: Name,
    },
    /// The type of a callable. Boxed so other types stay small.
    Function(Arc<FunctionType>),
    /// A `|` union of types, used in `throws A | B` and in `type` aliases.
    Union(Arc<[Type]>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EnumType {
    pub key: ItemKey,
    pub arity: usize,
    pub arguments: Arc<[Type]>,
}

/// A callable's parameter types, return type and the errors it may throw.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FunctionType {
    pub(super) parameters: Vec<FunctionParam>,
    pub(super) return_type: Type,
    pub(super) effects: EffectSet,
    pub(super) contracts: Contracts,
}

/// One slot of a function type. Defaults are not part of the type. Binding names are
/// rendered but not compared.
#[derive(Clone, Debug)]
pub(crate) struct FunctionParam {
    pub(super) mutable: bool,
    /// `None` is a positional slot (`_`).
    pub(super) label: Option<Name>,
    pub(super) binding: Option<Name>,
    pub(super) ty: Type,
    /// Whether the remaining parameter may still be omitted. Defaults are not
    /// compared as part of the type.
    pub(super) has_default: bool,
}

impl PartialEq for FunctionParam {
    fn eq(&self, other: &Self) -> bool {
        self.mutable == other.mutable && self.label == other.label && self.ty == other.ty
    }
}

impl Eq for FunctionParam {}

impl Hash for FunctionParam {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.mutable.hash(state);
        self.label.hash(state);
        self.ty.hash(state);
    }
}

impl FunctionParam {
    fn substitute(&self, types: &[Option<Type>]) -> Option<Self> {
        Some(Self {
            mutable: self.mutable,
            label: self.label,
            binding: self.binding,
            ty: self.ty.substitute(types)?,
            has_default: self.has_default,
        })
    }

    fn partially_substitute(&self, types: &[Option<Type>]) -> Self {
        Self {
            mutable: self.mutable,
            label: self.label,
            binding: self.binding,
            ty: self.ty.partially_substitute(types),
            has_default: self.has_default,
        }
    }
}

impl Display for FunctionParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mode = if self.mutable { "var " } else { "" };
        match (self.label, self.binding) {
            (None, None) => write!(f, "{mode}{}", self.ty),
            (None, Some(binding)) => write!(f, "_ {mode}{binding}: {}", self.ty),
            (Some(label), None) => write!(f, "{mode}{label}: {}", self.ty),
            (Some(label), Some(binding)) if label == binding => {
                write!(f, "{mode}{label}: {}", self.ty)
            }
            (Some(label), Some(binding)) => write!(f, "{label} {mode}{binding}: {}", self.ty),
        }
    }
}

impl Type {
    pub(super) fn function(
        parameters: Vec<FunctionParam>,
        return_type: Type,
        effects: EffectSet,
    ) -> Self {
        Self::Function(Arc::new(FunctionType {
            parameters,
            return_type,
            effects,
            contracts: Contracts::default(),
        }))
    }

    pub(super) fn with_contracts(mut self, contracts: Contracts) -> Self {
        if let Self::Function(function) = &mut self {
            Arc::make_mut(function).contracts = contracts;
        }
        self
    }

    pub(super) fn is_never(&self) -> bool {
        *self == Self::Builtin(Primitive::Never)
    }

    /// Whether a value of this type may be used where `expected` is required.
    ///
    /// `Never` inhabits every type. It does not erase a thrown error. A function type inhabits
    /// another when labels, parameter types, and the return type agree and every thrown error is
    /// allowed. Any other type inhabits only itself.
    pub(super) fn inhabits(&self, expected: &Self) -> bool {
        if self.is_never() || self == expected || *expected == Self::Builtin(Primitive::Any) {
            return true;
        }
        if let Self::Union(members) = self {
            return members.iter().all(|member| member.inhabits(expected));
        }
        if let Self::Union(members) = expected {
            return members.iter().any(|member| self.inhabits(member));
        }
        let (Self::Function(actual), Self::Function(wanted)) = (self, expected) else {
            return false;
        };
        actual.parameters == wanted.parameters
            && actual.return_type == wanted.return_type
            && actual.contracts.supplies(&wanted.contracts)
            && actual
                .effects
                .iter()
                .all(|error| wanted.effects.iter().any(|allowed| allowed == error))
    }

    pub(super) fn runtime_testable(&self) -> bool {
        match self {
            Self::Builtin(_) | Self::Struct(_) => true,
            Self::Enum(enumeration) => enumeration.arity == 0,
            _ => false,
        }
    }

    /// Errors this function type throws that `expected` does not allow, when labels, parameter
    /// types, and the return type already agree.
    pub(super) fn throws_beyond(&self, expected: &Self) -> Option<Vec<Type>> {
        let (Self::Function(actual), Self::Function(wanted)) = (self, expected) else {
            return None;
        };
        if actual.parameters != wanted.parameters || actual.return_type != wanted.return_type {
            return None;
        }
        let extra: Vec<Type> = actual
            .effects
            .iter()
            .filter(|error| !wanted.effects.iter().any(|allowed| allowed == *error))
            .cloned()
            .collect();
        (!extra.is_empty()).then_some(extra)
    }

    pub(super) fn union(members: impl IntoIterator<Item = Type>) -> Self {
        let mut types: Vec<Type> = Vec::new();
        for member in members {
            match member {
                Self::Union(nested) => types.extend(nested.iter().cloned()),
                other => types.push(other),
            }
        }
        types.sort_by_key(|left| left.to_string());
        types.dedup();
        match types.len() {
            0 => Self::Builtin(Primitive::Never),
            1 => types.pop().unwrap(),
            _ => Self::Union(types.into()),
        }
    }

    pub(super) fn members(&self) -> &[Type] {
        match self {
            Self::Union(members) => members.as_ref(),
            other => std::slice::from_ref(other),
        }
    }
}

/// The errors a computation may throw, as a set of types.
///
/// The order is canonical (by rendered name, then insertion), so two sets with the same members
/// compare equal however they were built.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct EffectSet {
    errors: Vec<Type>,
}

impl EffectSet {
    /// Add `error`; returns whether it was new.
    pub(super) fn insert(&mut self, error: Type) -> bool {
        if self.errors.contains(&error) {
            return false;
        }
        let name = error.to_string();
        let position = self
            .errors
            .partition_point(|existing| existing.to_string() <= name);
        self.errors.insert(position, error);
        true
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Type> {
        self.errors.iter()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// Replace type parameters in every member; a member that cannot be substituted is dropped.
    pub(super) fn substitute(&self, types: &[Option<Type>]) -> Self {
        self.iter()
            .filter_map(|error| error.substitute(types))
            .collect()
    }

    /// `throws A | B`, with names sorted and repeated names shown once; `None` when empty.
    pub(crate) fn label(&self) -> Option<String> {
        let mut names: Vec<_> = self.iter().map(ToString::to_string).collect();
        names.dedup();
        (!names.is_empty()).then(|| format!("throws {}", names.join(" | ")))
    }
}

impl FromIterator<Type> for EffectSet {
    fn from_iter<I: IntoIterator<Item = Type>>(iter: I) -> Self {
        let mut set = Self::default();
        for error in iter {
            set.insert(error);
        }
        set
    }
}

impl Extend<Type> for EffectSet {
    fn extend<I: IntoIterator<Item = Type>>(&mut self, iter: I) {
        for error in iter {
            self.insert(error);
        }
    }
}

impl Type {
    pub(super) fn substitute(&self, types: &[Option<Self>]) -> Option<Self> {
        match self {
            Self::Builtin(_) | Self::Hole | Self::Struct(_) => Some(self.clone()),
            Self::Enum(enumeration) => Some(Self::Enum(Arc::new(EnumType {
                key: enumeration.key,
                arity: enumeration.arity,
                arguments: enumeration
                    .arguments
                    .iter()
                    .map(|ty| ty.substitute(types))
                    .collect::<Option<_>>()?,
            }))),
            Self::Parameter { index, .. } => types[*index].clone(),
            Self::Applied(name, args) => Some(Self::Applied(
                *name,
                args.iter()
                    .map(|ty| ty.substitute(types))
                    .collect::<Option<_>>()?,
            )),
            Self::Function(function) => Some(
                Self::function(
                    function
                        .parameters
                        .iter()
                        .map(|parameter| parameter.substitute(types))
                        .collect::<Option<_>>()?,
                    function.return_type.substitute(types)?,
                    function.effects.substitute(types),
                )
                .with_contracts(function.contracts.map_types(|ty| ty.substitute(types))?),
            ),
            Self::Union(members) => members
                .iter()
                .map(|ty| ty.substitute(types))
                .collect::<Option<Vec<_>>>()
                .map(Self::union),
        }
    }
}

impl Type {
    pub(super) fn partially_substitute(&self, types: &[Option<Self>]) -> Self {
        match self {
            Self::Parameter { index, .. } => types[*index].clone().unwrap_or(Self::Hole),
            Self::Enum(enumeration) => Self::Enum(Arc::new(EnumType {
                key: enumeration.key,
                arity: enumeration.arity,
                arguments: enumeration
                    .arguments
                    .iter()
                    .map(|ty| ty.partially_substitute(types))
                    .collect(),
            })),
            Self::Applied(name, arguments) => Self::Applied(
                *name,
                arguments
                    .iter()
                    .map(|ty| ty.partially_substitute(types))
                    .collect(),
            ),
            Self::Function(function) => Self::function(
                function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.partially_substitute(types))
                    .collect(),
                function.return_type.partially_substitute(types),
                function
                    .effects
                    .iter()
                    .map(|ty| ty.partially_substitute(types))
                    .collect(),
            )
            .with_contracts(
                function
                    .contracts
                    .map_types(|ty| Some(ty.partially_substitute(types)))
                    .expect("partial substitution always produces a type"),
            ),
            Self::Union(members) => {
                Self::union(members.iter().map(|ty| ty.partially_substitute(types)))
            }
            _ => self.clone(),
        }
    }

    pub(super) fn contains_hole(&self) -> bool {
        match self {
            Self::Hole => true,
            Self::Enum(enumeration) => enumeration.arguments.iter().any(Self::contains_hole),
            Self::Applied(_, args) => args.iter().any(Self::contains_hole),
            Self::Function(function) => {
                function
                    .parameters
                    .iter()
                    .any(|parameter| parameter.ty.contains_hole())
                    || function.return_type.contains_hole()
                    || function.effects.iter().any(Self::contains_hole)
            }
            Self::Union(members) => members.iter().any(Self::contains_hole),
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
        if let Self::Enum(enumeration) = self
            && !enumeration.arguments.is_empty()
        {
            write!(f, "{}<", enumeration.key.name)?;
            for (index, argument) in enumeration.arguments.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{argument}")?;
            }
            return f.write_str(">");
        }
        if let Self::Function(function) = self {
            function
                .contracts
                .render(f, |slot| function.parameters.get(slot)?.binding)?;
            f.write_str("function(")?;
            for (index, parameter) in function.parameters.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{parameter}")?;
            }
            write!(f, ") -> {}", function.return_type)?;
            if let Some(label) = function.effects.label() {
                write!(f, " {label}")?;
            }
            return Ok(());
        }
        if let Self::Union(members) = self {
            for (index, member) in members.iter().enumerate() {
                if index > 0 {
                    f.write_str(" | ")?;
                }
                write!(f, "{member}")?;
            }
            return Ok(());
        }
        f.write_str(match self {
            Self::Builtin(primitive) => primitive.display(),
            Self::Struct(key) => key.name.as_str(),
            Self::Enum(enumeration) => enumeration.key.name.as_str(),
            Self::Parameter { name, .. } => name.as_str(),
            Self::Hole => "?",
            Self::Applied(..) | Self::Function(_) | Self::Union(_) => unreachable!(),
        })
    }
}

#[cfg(test)]
mod tests {
    use nieve_base::Name;

    use super::{EffectSet, FunctionParam, Primitive, Type};
    use crate::semantic::def_key::{FunctionKey, ItemKey, ItemKind};

    fn unlabeled(ty: Type) -> FunctionParam {
        FunctionParam {
            mutable: false,
            label: None,
            binding: None,
            ty,
            has_default: false,
        }
    }

    fn error(name: &str, index: usize) -> Type {
        Type::Struct(ItemKey::new(0, ItemKind::Struct, Name::new(name), index))
    }

    #[test]
    fn effect_sets_are_canonical() {
        let forward: EffectSet = [error("Timeout", 0), error("Invalid", 1)]
            .into_iter()
            .collect();
        let mut backward = EffectSet::default();
        assert!(backward.insert(error("Invalid", 1)));
        assert!(backward.insert(error("Timeout", 0)));
        assert!(!backward.insert(error("Timeout", 0)));
        assert_eq!(forward, backward);
        assert_eq!(forward.label().as_deref(), Some("throws Invalid | Timeout"));
        // Two distinct types with one name are both members but are named once.
        let shadowed: EffectSet = [error("Invalid", 1), error("Invalid", 2)]
            .into_iter()
            .collect();
        assert_eq!(shadowed.iter().count(), 2);
        assert_eq!(shadowed.label().as_deref(), Some("throws Invalid"));
        assert_eq!(EffectSet::default().label(), None);
    }

    #[test]
    fn function_types_render_and_substitute() {
        let parameter = Type::Parameter {
            function: std::sync::Arc::new(FunctionKey {
                file: crate::FileId::new(0),
                name: Name::new("f"),
                overload: 0,
            }),
            index: 0,
            name: Name::new("E"),
        };
        let ty = Type::function(
            vec![
                unlabeled(Type::Builtin(Primitive::Int64)),
                unlabeled(Type::Hole),
            ],
            Type::Builtin(Primitive::Bool),
            [parameter, error("Invalid", 1)].into_iter().collect(),
        );
        assert_eq!(
            ty.to_string(),
            "function(Int, ?) -> Bool throws E | Invalid"
        );
        assert!(ty.contains_hole());
        let substituted = ty.partially_substitute(&[Some(error("Timeout", 2))]);
        assert_eq!(
            substituted.to_string(),
            "function(Int, ?) -> Bool throws Invalid | Timeout"
        );
        assert_eq!(
            ty.substitute(&[Some(error("Timeout", 2))]),
            Some(substituted)
        );
    }
}
