//! Owned, position-independent identities for declarations.
//!
//! A [`DefKey`] names a declaration by what it is rather than by where it sits in this
//! analysis's internal vectors. Inserting an unrelated function, or a declaration in another
//! file, leaves every other key unchanged. Analysis still keeps its vectors and indices
//! internally; keys are what models store and compare.
//!
//! Keys are plain values today. Each one is shaped so it can later become a
//! `#[salsa::interned]` struct without changing what it identifies.

use nieve_base::{FileId, Name};

/// The kind of a named file-level item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ItemKind {
    Attribute,
    Struct,
    Enum,
    Type,
    Trait,
    Constant,
    Operation,
    Diagnostic,
    Requirement,
}

/// A struct, constant or operation, keyed by file, kind, and name. The ordinal distinguishes
/// repeated declarations of that same name in recovered or erroneous code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ItemKey {
    pub(crate) file: FileId,
    pub(crate) kind: ItemKind,
    pub(crate) name: Name,
    pub(crate) ordinal: usize,
}

impl ItemKey {
    pub(crate) fn attribute(file: usize, name: Name, ordinal: usize) -> Self {
        Self::new(file, ItemKind::Attribute, name, ordinal)
    }

    /// Give the struct's type parameters an identity shared by its fields and initializers.
    pub(super) fn struct_binder(self) -> FunctionKey {
        debug_assert_eq!(self.kind, ItemKind::Struct);
        FunctionKey {
            attribute: false,
            file: self.file,
            name: self.name,
            overload: usize::MAX,
        }
    }

    pub(crate) fn new(file: usize, kind: ItemKind, name: Name, ordinal: usize) -> Self {
        Self {
            file: FileId::new(file),
            kind,
            name,
            ordinal,
        }
    }
}

/// A callable: its file, its name, and its position among same-named callables in that file.
///
/// Initializers are named after their struct. Keying by name keeps a function's identity when
/// unrelated functions are added or removed around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct FunctionKey {
    pub(crate) attribute: bool,
    pub(crate) file: FileId,
    pub(crate) name: Name,
    pub(crate) overload: usize,
}

/// What owns a body's local bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum BodyKey {
    Function(FunctionKey),
    /// A struct's synthesized builder, whose bodies are field defaults.
    Item(ItemKey),
    /// File-level expressions such as constant initializers.
    File(FileId),
}

/// The identity of a declaration that references point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum DefKey {
    Item(ItemKey),
    Function(FunctionKey),
    Module(FileId),
    AttributeSite {
        owner: BodyKey,
        offset: usize,
    },
    BuiltinType {
        module: usize,
        declaration: usize,
    },
    Parameter {
        owner: FunctionKey,
        index: usize,
    },
    Label {
        owner: FunctionKey,
        index: usize,
    },
    TypeParameter {
        owner: FunctionKey,
        index: usize,
    },
    AssociatedEffect {
        owner: ItemKey,
        name: Name,
    },
    Field {
        owner: ItemKey,
        index: usize,
    },
    Variant {
        owner: ItemKey,
        name: Name,
    },
    VariantField {
        owner: ItemKey,
        variant: Name,
        name: Name,
    },
    LoopLabel {
        owner: BodyKey,
        ordinal: usize,
    },
    Local {
        owner: BodyKey,
        index: usize,
    },
}

impl DefKey {
    pub(crate) fn defining_file(self, origins: &[super::ModuleOrigin]) -> Option<FileId> {
        match self {
            Self::Module(file) => Some(file),
            Self::Item(item)
            | Self::AssociatedEffect { owner: item, .. }
            | Self::Field { owner: item, .. }
            | Self::Variant { owner: item, .. }
            | Self::VariantField { owner: item, .. } => Some(item.file),
            Self::Function(owner)
            | Self::Parameter { owner, .. }
            | Self::Label { owner, .. }
            | Self::TypeParameter { owner, .. } => Some(owner.file),
            Self::LoopLabel { owner, .. }
            | Self::Local { owner, .. }
            | Self::AttributeSite { owner, .. } => Some(match owner {
                BodyKey::Function(function) => function.file,
                BodyKey::Item(item) => item.file,
                BodyKey::File(file) => file,
            }),
            Self::BuiltinType { module, .. } => origins.iter().position(
                |origin| matches!(origin, super::ModuleOrigin::Bundled(index) if *index == module),
            ).map(FileId::new),
        }
    }

    pub(crate) fn is_struct(self) -> bool {
        matches!(
            self,
            Self::Item(ItemKey {
                kind: ItemKind::Struct,
                ..
            })
        )
    }
}

/// Assign function keys in declaration order: the `n`th callable named `name` in a file gets
/// overload `n`.
pub(crate) fn function_keys(
    callables: impl IntoIterator<Item = (usize, Name)>,
) -> Vec<FunctionKey> {
    let mut seen = std::collections::HashMap::<(usize, Name), usize>::new();
    callables
        .into_iter()
        .map(|(file, name)| {
            let overload = seen.entry((file, name)).or_default();
            let key = FunctionKey {
                attribute: false,
                file: FileId::new(file),
                name,
                overload: *overload,
            };
            *overload += 1;
            key
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use nieve_base::Name;

    use super::function_keys;

    #[test]
    fn overloads_count_per_file_and_name() {
        let keys = function_keys([
            (0, Name::new("area")),
            (0, Name::new("main")),
            (0, Name::new("area")),
            (1, Name::new("area")),
        ]);
        let overloads: Vec<_> = keys.iter().map(|key| key.overload).collect();
        assert_eq!(overloads, [0, 0, 1, 0]);
        assert_ne!(keys[0], keys[3]);
    }
}
