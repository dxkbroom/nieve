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
    Vec,

    Any,
    Bool,
    Never,
    String,
    Char,
    Bytes,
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
        Self::Vec,
        Self::Any,
        Self::Bool,
        Self::Never,
        Self::String,
        Self::Char,
        Self::Bytes,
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
            Self::Vec => "list",
            Self::Any => "any",
            Self::Bool => "bool",
            Self::Never => "never",
            Self::String => "string",
            Self::Char => "char",
            Self::Bytes => "bytes",
            Self::Unit => "unit",
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/primitive_display.rs"));

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    Builtin(Primitive),
    Hole,
    EffectErrors(Name),
    Applied(Primitive, Arc<[Type]>),
    Struct(Arc<NominalType>),
    Enum(Arc<NominalType>),
    Trait(Arc<TraitType>),
    EntityRef(super::lang::ReferenceKind, ItemKey),
    Opaque(Arc<NominalType>),
    Associated {
        subject: Option<Box<Type>>,
        name: Name,
    },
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
pub(crate) struct NominalType {
    pub key: ItemKey,
    pub arity: usize,
    pub arguments: Arc<[Type]>,
}

impl NominalType {
    pub(crate) fn member_type(&self, ty: Option<&Type>) -> Option<Type> {
        ty?.substitute(&self.arguments.iter().cloned().map(Some).collect::<Vec<_>>())
    }
}

/// A trait applied to its ordinary and associated arguments.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TraitType {
    pub(crate) key: ItemKey,
    pub(super) public: bool,
    pub(super) default_storage: Option<Name>,
    pub(super) arity: usize,
    pub(super) arguments: Vec<Type>,
    pub(super) type_slots: Vec<Name>,
    pub(super) effect_slots: Vec<Name>,
    pub(super) associated_types: Vec<(Name, Type)>,
    pub(super) associated_effects: Vec<(Name, EffectSet)>,
}

impl TraitType {
    pub(super) fn associated_type(&self, name: Name) -> Option<&Type> {
        self.associated_types
            .iter()
            .find(|(slot, _)| *slot == name)
            .map(|(_, ty)| ty)
    }

    pub(super) fn associated_effect(&self, name: Name) -> Option<EffectSet> {
        self.effect_slots.contains(&name).then(|| {
            self.associated_effects
                .iter()
                .find(|(slot, _)| *slot == name)
                .map(|(_, effects)| effects.clone())
                .unwrap_or_default()
        })
    }

    fn map_types(&self, map: impl Fn(&Type) -> Option<Type>) -> Option<Self> {
        let mut result = Self {
            arguments: self.arguments.iter().map(&map).collect::<Option<_>>()?,
            associated_types: self
                .associated_types
                .iter()
                .map(|(name, ty)| Some((*name, map(ty)?)))
                .collect::<Option<_>>()?,
            ..self.clone()
        };
        for (_, effects) in &mut result.associated_effects {
            *effects = effects.clone().with_errors(effects.iter().filter_map(&map));
        }
        Some(result)
    }
}

impl Display for TraitType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.key.name)?;
        let arguments = self
            .arguments
            .iter()
            .map(ToString::to_string)
            .chain(
                self.associated_types
                    .iter()
                    .map(|(name, ty)| format!("{name}: {ty}")),
            )
            .chain(
                self.associated_effects
                    .iter()
                    .filter(|(_, effects)| !effects.is_empty())
                    .map(|(name, effects)| format!("{name}: {}", effects.label_parts().join(" "))),
            )
            .collect::<Vec<_>>();
        if !arguments.is_empty() {
            write!(f, "<{}>", arguments.join(", "))?;
        }
        Ok(())
    }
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

    fn substitute_partial(&self, types: &[Option<Type>], binder: Option<&FunctionKey>) -> Self {
        Self {
            mutable: self.mutable,
            label: self.label,
            binding: self.binding,
            ty: self.ty.substitute_partial(types, binder),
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
            && actual.effects.within(&wanted.effects)
    }

    pub(super) fn runtime_testable(&self) -> bool {
        match self {
            Self::Builtin(_) => true,
            Self::Struct(shape) | Self::Enum(shape) => shape.arity == 0,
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

/// The suspension, errors, requirements, and associated effects a computation may have.
///
/// The order is canonical (by rendered name, then insertion), so two sets with the same members
/// compare equal however they were built.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct EffectSet {
    pub(crate) suspends: bool,
    pub(super) projections: Vec<Name>,
    non_suspending: Vec<Name>,
    infallible: Vec<Name>,
    errors: Vec<Type>,
    /// Required contextual identities, ordered by `(file, name, ordinal)`.
    pub(crate) requirements: Vec<super::def_key::ItemKey>,
}

impl EffectSet {
    pub(crate) fn merge(&mut self, other: &Self) {
        self.suspends |= other.suspends;
        for &projection in &other.projections {
            self.copy_projection(other, projection);
        }
        self.extend(other.iter().cloned());
        for &requirement in &other.requirements {
            self.insert_requirement(requirement);
        }
    }

    pub(crate) fn insert_requirement(&mut self, requirement: super::def_key::ItemKey) {
        if let Err(index) = self.requirements.binary_search(&requirement) {
            self.requirements.insert(index, requirement);
        }
    }

    /// Drop one requirement identity; pending payloads land in later PRs.
    #[allow(dead_code)] // Wired for `provide` / `satisfy` in req/04.
    pub(crate) fn satisfy(&self, requirement: super::def_key::ItemKey) -> Self {
        let mut result = self.clone();
        result.requirements.retain(|entry| *entry != requirement);
        result
    }

    pub(super) fn insert_projection(&mut self, projection: Name) {
        self.insert_projection_with_bounds(projection, false, false);
    }

    pub(super) fn insert_projection_with_bounds(
        &mut self,
        projection: Name,
        non_suspending: bool,
        infallible: bool,
    ) {
        match self
            .projections
            .binary_search_by_key(&projection.as_str(), |name| name.as_str())
        {
            Ok(_) => {
                if !non_suspending {
                    self.non_suspending.retain(|name| *name != projection);
                }
                if !infallible {
                    self.infallible.retain(|name| *name != projection);
                }
            }
            Err(index) => {
                self.projections.insert(index, projection);
                if non_suspending {
                    self.non_suspending.push(projection);
                }
                if infallible {
                    self.infallible.push(projection);
                }
            }
        }
    }

    pub(super) fn copy_projection(&mut self, source: &Self, projection: Name) {
        self.insert_projection_with_bounds(
            projection,
            source.non_suspending.contains(&projection),
            source.infallible.contains(&projection),
        );
    }

    pub(super) fn clear_projections(&mut self) {
        self.projections.clear();
        self.non_suspending.clear();
        self.infallible.clear();
    }

    pub(super) fn may_suspend(&self) -> bool {
        self.suspends
            || self
                .projections
                .iter()
                .any(|name| !self.non_suspending.contains(name))
    }

    pub(super) fn may_throw(&self) -> bool {
        !self.errors.is_empty()
            || self
                .projections
                .iter()
                .any(|name| !self.infallible.contains(name))
    }

    pub(super) fn within(&self, allowed: &Self) -> bool {
        (!self.suspends || allowed.suspends)
            && self.projections.iter().all(|projection| {
                allowed.projections.contains(projection)
                    && (!allowed.infallible.contains(projection)
                        || self.infallible.contains(projection))
                    && (!allowed.non_suspending.contains(projection)
                        || self.non_suspending.contains(projection))
            })
            && self
                .errors
                .iter()
                .all(|error| allowed.errors.contains(error))
            && self
                .requirements
                .iter()
                .all(|requirement| allowed.requirements.contains(requirement))
    }

    pub(crate) fn without_errors(&self) -> Self {
        let mut result = self.clone();
        result.errors.clear();
        result
            .projections
            .retain(|name| !result.non_suspending.contains(name));
        result.non_suspending.clear();
        result.infallible.clone_from(&result.projections);
        result
    }

    pub(super) fn masks_errors(&self, projection: Name) -> bool {
        self.infallible.contains(&projection)
    }

    pub(super) fn errors_type(&self) -> Type {
        Type::union(
            self.errors.iter().cloned().chain(
                self.projections
                    .iter()
                    .filter(|name| !self.infallible.contains(name))
                    .map(|&name| Type::EffectErrors(name)),
            ),
        )
    }

    pub(super) fn apply_arguments(&self, arguments: &[(Name, EffectSet)]) -> Self {
        if arguments.is_empty() {
            return self.clone();
        }
        let mut result = self.clone().with_errors(
            self.iter()
                .flat_map(|error| error.apply_effect_arguments(arguments).members().to_vec())
                .filter(|error| !error.is_never()),
        );
        result.clear_projections();
        for &projection in &self.projections {
            if let Some((_, effect)) = arguments.iter().find(|(name, _)| *name == projection) {
                if self.infallible.contains(&projection) {
                    result.merge(&effect.without_errors());
                } else {
                    result.merge(effect);
                }
            } else {
                result.copy_projection(self, projection);
            }
        }
        result
    }

    pub(crate) fn with_errors(mut self, errors: impl IntoIterator<Item = Type>) -> Self {
        self.errors.clear();
        self.extend(errors);
        self
    }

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

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Type> {
        self.errors.iter()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.errors.is_empty()
            && !self.suspends
            && self.projections.is_empty()
            && self.requirements.is_empty()
    }

    /// Replace type parameters in every member; a member that cannot be substituted is dropped.
    pub(super) fn substitute(&self, types: &[Option<Type>]) -> Self {
        self.clone()
            .with_errors(self.iter().filter_map(|error| error.substitute(types)))
    }

    pub(super) fn label_parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.suspends {
            parts.push("suspend".into());
        }
        let mut names: Vec<_> = self.iter().map(ToString::to_string).collect();
        names.dedup();
        if !names.is_empty() {
            parts.push(format!("throws {}", names.join(" | ")));
        }
        if !self.requirements.is_empty() {
            let names: Vec<_> = self
                .requirements
                .iter()
                .map(|requirement| requirement.name.to_string())
                .collect();
            parts.push(format!("requires {}", names.join(", ")));
        }
        parts
    }

    pub(crate) fn label(&self) -> Option<String> {
        let requires = if self.requirements.is_empty() {
            None
        } else {
            let names: Vec<_> = self
                .requirements
                .iter()
                .map(|requirement| requirement.name.to_string())
                .collect();
            Some(format!("requires {}", names.join(", ")))
        };
        if !self.projections.is_empty() {
            let effects = format!(
                "effects {}",
                self.projections
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            return Some(match requires {
                Some(requires) => format!("{effects} {requires}"),
                None => effects,
            });
        }
        let parts = self.label_parts();
        (!parts.is_empty()).then(|| {
            let prefix = if self.suspends { "effects " } else { "" };
            format!("{prefix}{}", parts.join(" "))
        })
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
    pub(super) fn record(key: ItemKey, arity: usize) -> Self {
        Self::Struct(Arc::new(NominalType {
            key,
            arity,
            arguments: Arc::new([]),
        }))
    }

    pub(super) fn opaque(key: ItemKey, arity: usize) -> Self {
        Self::Opaque(Arc::new(NominalType {
            key,
            arity,
            arguments: Arc::new([]),
        }))
    }

    pub(super) fn with_nominal_arguments(&self, arguments: Arc<[Type]>) -> Self {
        let with = |shape: &NominalType| {
            Arc::new(NominalType {
                key: shape.key,
                arity: shape.arity,
                arguments,
            })
        };
        match self {
            Self::Struct(shape) => Self::Struct(with(shape)),
            Self::Enum(shape) => Self::Enum(with(shape)),
            Self::Opaque(shape) => Self::Opaque(with(shape)),
            _ => unreachable!("only nominal types have nominal arguments"),
        }
    }

    pub(super) fn substitute(&self, types: &[Option<Self>]) -> Option<Self> {
        match self {
            Self::Builtin(_) | Self::Hole | Self::EntityRef(..) | Self::EffectErrors(_) => {
                Some(self.clone())
            }
            Self::Trait(trait_type) => trait_type
                .map_types(|ty| ty.substitute(types))
                .map(|ty| Self::Trait(Arc::new(ty))),
            Self::Associated { subject, name } => Some(Self::Associated {
                subject: match subject {
                    Some(subject) => Some(Box::new(subject.substitute(types)?)),
                    None => None,
                },
                name: *name,
            }),
            Self::Struct(shape) | Self::Enum(shape) | Self::Opaque(shape) => Some(
                self.with_nominal_arguments(
                    shape
                        .arguments
                        .iter()
                        .map(|ty| ty.substitute(types))
                        .collect::<Option<_>>()?,
                ),
            ),
            Self::Parameter { index, .. } => types
                .get(*index)
                .cloned()
                .unwrap_or_else(|| Some(self.clone())),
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
    pub(super) fn apply_effect_arguments(&self, arguments: &[(Name, EffectSet)]) -> Self {
        if arguments.is_empty() {
            return self.clone();
        }
        let apply = |ty: &Self| ty.apply_effect_arguments(arguments);
        match self {
            Self::EffectErrors(name) => arguments
                .iter()
                .find(|(parameter, _)| parameter == name)
                .map_or_else(|| self.clone(), |(_, effect)| effect.errors_type()),
            Self::Struct(shape) | Self::Enum(shape) | Self::Opaque(shape) => {
                self.with_nominal_arguments(shape.arguments.iter().map(apply).collect())
            }
            Self::Applied(primitive, types) => {
                Self::Applied(*primitive, types.iter().map(apply).collect())
            }
            Self::Function(function) => Self::function(
                function
                    .parameters
                    .iter()
                    .map(|parameter| FunctionParam {
                        ty: apply(&parameter.ty),
                        ..parameter.clone()
                    })
                    .collect(),
                apply(&function.return_type),
                function.effects.apply_arguments(arguments),
            )
            .with_contracts(
                function
                    .contracts
                    .map_types(|ty| Some(apply(ty)))
                    .expect("total substitution"),
            ),
            Self::Trait(trait_type) => Self::Trait(Arc::new(
                trait_type
                    .map_types(|ty| Some(apply(ty)))
                    .expect("total substitution"),
            )),
            Self::Associated { subject, name } => Self::Associated {
                subject: subject.as_deref().map(|ty| Box::new(apply(ty))),
                name: *name,
            },
            Self::Union(members) => Self::union(members.iter().map(apply)),
            _ => self.clone(),
        }
    }

    pub(super) fn partially_substitute(&self, types: &[Option<Self>]) -> Self {
        self.substitute_partial(types, None)
    }

    pub(super) fn substitute_partial(
        &self,
        types: &[Option<Self>],
        binder: Option<&FunctionKey>,
    ) -> Self {
        match self {
            Self::Parameter {
                function, index, ..
            } if binder.is_none_or(|binder| binder == function.as_ref()) => {
                types.get(*index).cloned().flatten().unwrap_or(Self::Hole)
            }
            Self::Trait(trait_type) => Self::Trait(Arc::new(
                trait_type
                    .map_types(|ty| Some(ty.substitute_partial(types, binder)))
                    .unwrap(),
            )),
            Self::Associated { subject, name } => Self::Associated {
                subject: subject
                    .as_deref()
                    .map(|ty| Box::new(ty.substitute_partial(types, binder))),
                name: *name,
            },
            Self::Struct(shape) | Self::Enum(shape) | Self::Opaque(shape) => self
                .with_nominal_arguments(
                    shape
                        .arguments
                        .iter()
                        .map(|ty| ty.substitute_partial(types, binder))
                        .collect(),
                ),
            Self::Applied(name, arguments) => Self::Applied(
                *name,
                arguments
                    .iter()
                    .map(|ty| ty.substitute_partial(types, binder))
                    .collect(),
            ),
            Self::Function(function) => Self::function(
                function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.substitute_partial(types, binder))
                    .collect(),
                function.return_type.substitute_partial(types, binder),
                function.effects.clone().with_errors(
                    function
                        .effects
                        .iter()
                        .map(|ty| ty.substitute_partial(types, binder)),
                ),
            )
            .with_contracts(
                function
                    .contracts
                    .map_types(|ty| Some(ty.substitute_partial(types, binder)))
                    .expect("partial substitution always produces a type"),
            ),
            Self::Union(members) => Self::union(
                members
                    .iter()
                    .map(|ty| ty.substitute_partial(types, binder)),
            ),
            _ => self.clone(),
        }
    }

    pub(super) fn contains_hole(&self) -> bool {
        match self {
            Self::Hole => true,
            Self::Trait(trait_type) => trait_type.arguments.iter().any(Self::contains_hole),
            Self::Associated { subject, .. } => subject.as_deref().is_some_and(Self::contains_hole),
            Self::Struct(shape) | Self::Enum(shape) | Self::Opaque(shape) => {
                shape.arguments.iter().any(Self::contains_hole)
            }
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

    /// Replace holes in `self` with the parallel structure from `expected` when shapes agree.
    pub(super) fn fill_holes_from(&self, expected: &Self) -> Self {
        match (self, expected) {
            (Self::Hole, expected) => expected.clone(),
            (Self::Struct(got), Self::Struct(wanted))
            | (Self::Enum(got), Self::Enum(wanted))
            | (Self::Opaque(got), Self::Opaque(wanted))
                if got.key == wanted.key && got.arguments.len() == wanted.arguments.len() =>
            {
                self.with_nominal_arguments(
                    got.arguments
                        .iter()
                        .zip(wanted.arguments.iter())
                        .map(|(got, wanted)| got.fill_holes_from(wanted))
                        .collect(),
                )
            }
            (Self::Applied(got, got_args), Self::Applied(wanted, wanted_args))
                if got == wanted && got_args.len() == wanted_args.len() =>
            {
                Self::Applied(
                    *got,
                    got_args
                        .iter()
                        .zip(wanted_args.iter())
                        .map(|(got, wanted)| got.fill_holes_from(wanted))
                        .collect(),
                )
            }
            (Self::Function(got), Self::Function(wanted))
                if got.parameters.len() == wanted.parameters.len() =>
            {
                Self::function(
                    got.parameters
                        .iter()
                        .zip(&wanted.parameters)
                        .map(|(got, wanted)| FunctionParam {
                            ty: got.ty.fill_holes_from(&wanted.ty),
                            ..got.clone()
                        })
                        .collect(),
                    got.return_type.fill_holes_from(&wanted.return_type),
                    got.effects.clone(),
                )
                .with_contracts(got.contracts.clone())
            }
            (Self::Union(got), Self::Union(wanted)) if got.len() == wanted.len() => Self::union(
                got.iter()
                    .zip(wanted.iter())
                    .map(|(got, wanted)| got.fill_holes_from(wanted)),
            ),
            _ => self.clone(),
        }
    }
}

impl Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::EffectErrors(name) = self {
            return write!(f, "errors_of({name})");
        }
        if let Self::Applied(name, arguments) = self {
            write!(f, "{}<", primitive_display_name(name.hook()))?;
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{argument}")?;
            }
            return f.write_str(">");
        }
        if let Self::Struct(enumeration) | Self::Enum(enumeration) | Self::Opaque(enumeration) =
            self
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
        if let Self::Trait(trait_type) = self {
            return trait_type.fmt(f);
        }
        if let Self::Associated { subject, name } = self {
            if let Some(subject) = subject {
                write!(f, "{subject}::")?;
            }
            return name.fmt(f);
        }
        f.write_str(match self {
            Self::Builtin(primitive) => primitive_display_name(primitive.hook()),
            Self::Struct(shape) | Self::Enum(shape) | Self::Opaque(shape) => {
                shape.key.name.as_str()
            }
            Self::Parameter { name, .. } => name.as_str(),
            Self::EntityRef(_, key) => key.name.as_str(),
            Self::Hole => "?",
            Self::Applied(..)
            | Self::Function(_)
            | Self::Union(_)
            | Self::Trait(_)
            | Self::EffectErrors(_)
            | Self::Associated { .. } => unreachable!(),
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
        Type::record(ItemKey::new(0, ItemKind::Struct, Name::new(name), index), 0)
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
                attribute: false,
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

#[cfg(test)]
mod effect_algebra_tests {
    use super::*;

    #[test]
    fn errors_of_projects_the_substituted_error_union() {
        let name = Name::new("E");
        let left = Type::Builtin(Primitive::Bool);
        let right = Type::Builtin(Primitive::String);
        let mut variable = EffectSet::default();
        variable.insert_projection(name);
        assert_eq!(
            format!("{}", variable.errors_type()),
            format!("errors_of({name})")
        );

        let mut actual: EffectSet = [left.clone(), right.clone()].into_iter().collect();
        actual.suspends = true;
        let projected = variable
            .errors_type()
            .apply_effect_arguments(&[(name, actual)]);
        assert_eq!(projected, Type::union([left, right]));
    }

    #[test]
    fn without_errors_keeps_suspension_after_handling() {
        let name = Name::new("E");
        let error = Type::Builtin(Primitive::Bool);
        let mut variable = EffectSet::default();
        variable.insert_projection(name);
        let mut actual: EffectSet = [error.clone()].into_iter().collect();
        actual.suspends = true;
        let arguments = [(name, actual)];
        assert_eq!(
            variable.errors_type().apply_effect_arguments(&arguments),
            error
        );

        let residual = variable.without_errors();
        assert!(residual.errors_type().is_never());
        assert!(residual.within(&variable));
        assert!(!variable.within(&residual));
        let applied = residual.apply_arguments(&arguments);
        assert!(applied.may_suspend());
        assert!(!applied.may_throw());

        let mut joined = residual;
        joined.merge(&variable);
        assert_eq!(joined, variable);
    }
}
