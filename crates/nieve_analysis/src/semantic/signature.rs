//! Signatures and struct shapes read from a [`PackageScope`], as plain comparable values.
//!
//! These are what other code needs to know about a callable or struct without its body: when a
//! body changes they stay equal, so queries built on them are not re-run.

use std::collections::{BTreeMap, HashMap};

use crate::ast::{Function, ParameterLabel};

use super::resolve::{NodePath, PackageScope};

/// What kind of callable a [`CallableKey`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CallableKind {
    Function,
    Literal,
    Loader,
    Searcher,
    Initializer,
    CollectionConstructor,
    OperationFunction,
    /// An instance method declared in an inherent `impl`, with a `self` receiver.
    Method,
    /// An associated function declared in an inherent `impl`, without a receiver.
    AssociatedFunction,
    /// The builder synthesized for a struct, which named construction calls.
    Builder,
}

/// A callable's identity that does not depend on positions: its module, name, kind and its
/// place among callables of the same module, name and kind. Initializers and builders are
/// named after their struct. Adding or removing other callables leaves it unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallableKey {
    /// The module path, such as `app::main` or `nv::num`; a detached file uses its path.
    pub module: String,
    pub name: String,
    pub kind: CallableKind,
    pub overload: usize,
}

/// A struct's identity that does not depend on positions.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StructKey {
    pub module: String,
    pub name: String,
    pub overload: usize,
}

/// An enum's identity that does not depend on positions.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnumKey {
    pub module: String,
    pub name: String,
    pub overload: usize,
}

/// What names mean inside one module: callables (declared, imported or from the prelude), types
/// and constants, sorted by name. It changes only when one of those names changes meaning, not
/// when a body or an unrelated module changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleScope {
    pub callables: BTreeMap<String, Vec<CallableKey>>,
    /// Each type name and the type it denotes.
    pub types: BTreeMap<String, String>,
    /// Each constant and its type, if known.
    pub constants: BTreeMap<String, Option<String>>,
}

/// The stable keys of a package scope's callables and structs, and the reverse maps.
pub(crate) struct ScopeKeys {
    pub(crate) modules: Vec<String>,
    pub(crate) callables: Vec<CallableKey>,
    pub(crate) structs: Vec<StructKey>,
    pub(crate) enums: Vec<EnumKey>,
    pub(crate) callable_index: HashMap<CallableKey, usize>,
}

/// A declared callable's signature. Types are rendered as source text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionSignature {
    /// The name, or `None` for a declaration missing one.
    pub name: Option<String>,
    /// The declaring module.
    pub module: String,
    pub public: bool,
    pub type_parameters: Vec<String>,
    pub parameters: Vec<ParameterSignature>,
    pub return_type: Option<String>,
    /// The declared `throws` type.
    pub error_type: Option<String>,
    /// For an initializer, the struct it initializes.
    pub initializer_of: Option<StructKey>,
    /// The declared function type, such as
    /// `function(_ start: Int, _ end_exclusive: Int) -> Int throws InvalidRange`.
    /// Labels are part of the type; defaults are not. Unknown types render as `?`; errors are
    /// only those named by `throws`.
    pub declared_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParameterSignature {
    pub label: Option<String>,
    pub binding: Option<String>,
    pub ty: Option<String>,
    pub has_default: bool,
    pub mutable: bool,
}

/// An enum's name and variants, in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnumData {
    pub name: String,
    pub module: String,
    pub public: bool,
    pub type_parameters: Vec<String>,
    pub variants: Vec<VariantData>,
    /// Instance methods from inherent impls of this type.
    pub methods: Vec<CallableKey>,
    /// Associated functions from inherent impls of this type.
    pub associated_functions: Vec<CallableKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VariantData {
    pub name: Option<String>,
    pub payload: VariantPayload,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum VariantPayload {
    Unit,
    Positional { ty: Option<String> },
    Named { fields: Vec<FieldData> },
}

/// A struct's name and fields, in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StructData {
    pub name: String,
    pub module: String,
    pub public: bool,
    pub fields: Vec<FieldData>,
    /// Its custom initializers.
    pub initializers: Vec<CallableKey>,
    /// Instance methods from inherent impls of this type.
    pub methods: Vec<CallableKey>,
    /// Associated functions from inherent impls of this type.
    pub associated_functions: Vec<CallableKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldData {
    pub name: Option<String>,
    pub ty: Option<String>,
    pub mutable: bool,
    pub has_default: bool,
}

impl PackageScope {
    /// Stable keys for every callable and struct. `modules` names each input file.
    pub(crate) fn keys(&self, modules: Vec<String>) -> ScopeKeys {
        let struct_name = |index: usize| {
            self.records[index]
                .declaration
                .name
                .as_ref()
                .map_or_else(String::new, |name| name.text.to_string())
        };
        let mut seen = HashMap::<(String, String), usize>::new();
        let structs: Vec<_> = self
            .records
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let module = modules[record.file].clone();
                let name = struct_name(index);
                let overload = seen.entry((module.clone(), name.clone())).or_default();
                let key = StructKey {
                    module,
                    name,
                    overload: *overload,
                };
                *overload += 1;
                key
            })
            .collect();
        let mut seen = HashMap::<(String, String), usize>::new();
        let enums: Vec<_> = self
            .enumerations
            .iter()
            .map(|enumeration| {
                let module = modules[enumeration.file].clone();
                let name = enumeration
                    .declaration
                    .name
                    .as_ref()
                    .map_or_else(String::new, |name| name.text.to_string());
                let overload = seen.entry((module.clone(), name.clone())).or_default();
                let key = EnumKey {
                    module,
                    name,
                    overload: *overload,
                };
                *overload += 1;
                key
            })
            .collect();
        let builders: HashMap<_, _> = self
            .records
            .iter()
            .enumerate()
            .map(|(index, record)| (record.builder, index))
            .collect();
        let mut seen = HashMap::<(String, String, CallableKind), usize>::new();
        let callables: Vec<_> = (0..self.functions.len())
            .map(|index| {
                let (module, name, kind) = match self.declarations.get(index) {
                    Some((file, declaration, owner)) => {
                        let kind = match self.paths[index] {
                            NodePath::Function(_) => match declaration.phase {
                                crate::ast::CallablePhase::Runtime => CallableKind::Function,
                                crate::ast::CallablePhase::Literal => CallableKind::Literal,
                                crate::ast::CallablePhase::Loader => CallableKind::Loader,
                                crate::ast::CallablePhase::Searcher => CallableKind::Searcher,
                            },
                            NodePath::Initializer { .. } => CallableKind::Initializer,
                            NodePath::CollectionConstructor(_) => {
                                CallableKind::CollectionConstructor
                            }
                            NodePath::OperationFunction { .. } => CallableKind::OperationFunction,
                            NodePath::InherentFunction { .. }
                            | NodePath::TraitMethod { .. }
                            | NodePath::TraitFunction { .. }
                            | NodePath::Derived { .. } => {
                                if is_self_receiver(declaration) {
                                    CallableKind::Method
                                } else {
                                    CallableKind::AssociatedFunction
                                }
                            }
                        };
                        let name = match owner {
                            Some(owner) => struct_name(*owner),
                            None => declaration
                                .name
                                .as_ref()
                                .map_or_else(String::new, |name| name.text.to_string()),
                        };
                        (modules[*file].clone(), name, kind)
                    }
                    None => match builders.get(&index) {
                        Some(&record) => (
                            modules[self.records[record].file].clone(),
                            struct_name(record),
                            CallableKind::Builder,
                        ),
                        None => (String::new(), index.to_string(), CallableKind::Builder),
                    },
                };
                let overload = seen
                    .entry((module.clone(), name.clone(), kind))
                    .or_default();
                let key = CallableKey {
                    module,
                    name,
                    kind,
                    overload: *overload,
                };
                *overload += 1;
                key
            })
            .collect();
        ScopeKeys {
            callable_index: callables
                .iter()
                .enumerate()
                .map(|(index, key)| (key.clone(), index))
                .collect(),
            modules,
            callables,
            structs,
            enums,
        }
    }

    /// What names mean inside input file `file`.
    pub(crate) fn module_scope(&self, file: usize, keys: &ScopeKeys) -> ModuleScope {
        ModuleScope {
            callables: self.families[file]
                .iter()
                .map(|(name, indices)| {
                    let mut callables: Vec<_> = indices
                        .iter()
                        .map(|&index| keys.callables[index].clone())
                        .collect();
                    callables.sort();
                    (name.to_string(), callables)
                })
                .collect(),
            types: self.types[file]
                .iter()
                .map(|(name, ty)| (name.clone(), ty.to_string()))
                .collect(),
            constants: self.constants[file]
                .iter()
                .map(|(name, constant)| {
                    (
                        name.to_string(),
                        constant.definition.1.as_ref().map(ToString::to_string),
                    )
                })
                .collect(),
        }
    }

    /// The signature of declared callable `index`.
    pub(crate) fn function_signature(
        &self,
        index: usize,
        keys: &ScopeKeys,
    ) -> Option<FunctionSignature> {
        let (file, declaration, owner) = self.declarations.get(index)?;
        let function = &self.functions[index];
        Some(FunctionSignature {
            name: declaration.name.as_ref().map(|name| name.text.to_string()),
            module: keys.modules[*file].clone(),
            public: function.public,
            type_parameters: function
                .type_parameters
                .iter()
                .map(ToString::to_string)
                .collect(),
            parameters: function
                .parameters
                .iter()
                .map(|parameter| ParameterSignature {
                    label: parameter.label.map(|label| label.to_string()),
                    binding: parameter
                        .binding
                        .as_ref()
                        .map(|binding| binding.text.to_string()),
                    ty: parameter.ty.as_ref().map(ToString::to_string),
                    has_default: parameter.has_default,
                    mutable: parameter.mutable,
                })
                .collect(),
            return_type: function.return_type.as_ref().map(ToString::to_string),
            error_type: function.error_type.as_ref().map(ToString::to_string),
            initializer_of: owner.map(|owner| keys.structs[owner].clone()),
            declared_type: self
                .function_type(index, self.declared_effects(index))
                .to_string(),
        })
    }

    /// The name and fields of struct `index`.
    pub(crate) fn struct_data(&self, index: usize, keys: &ScopeKeys) -> Option<StructData> {
        let record = self.records.get(index)?;
        let builder = &self.functions[record.builder];
        Some(StructData {
            name: record.declaration.name.as_ref()?.text.to_string(),
            module: keys.modules[record.file].clone(),
            public: record.declaration.public,
            fields: record
                .declaration
                .fields
                .iter()
                .enumerate()
                .map(|(position, field)| {
                    let parameter = builder.parameters.get(position);
                    FieldData {
                        name: field.name.as_ref().map(|name| name.text.to_string()),
                        ty: parameter
                            .and_then(|parameter| parameter.ty.as_ref())
                            .map(ToString::to_string),
                        mutable: field.mutable,
                        has_default: field.default.is_some(),
                    }
                })
                .collect(),
            initializers: self
                .declarations
                .iter()
                .enumerate()
                .filter(|(_, (_, _, owner))| *owner == Some(index))
                .map(|(position, _)| keys.callables[position].clone())
                .collect(),
            methods: inherent_keys(self, keys, record.key, CallableKind::Method),
            associated_functions: inherent_keys(
                self,
                keys,
                record.key,
                CallableKind::AssociatedFunction,
            ),
        })
    }

    /// The name and variants of enum `index`.
    pub(crate) fn enum_data(&self, index: usize, keys: &ScopeKeys) -> Option<EnumData> {
        let enumeration = self.enumerations.get(index)?;
        Some(EnumData {
            name: enumeration.declaration.name.as_ref()?.text.to_string(),
            module: keys.modules[enumeration.file].clone(),
            public: enumeration.declaration.public,
            type_parameters: enumeration
                .declaration
                .type_parameters
                .iter()
                .map(|parameter| parameter.text.to_string())
                .collect(),
            variants: enumeration
                .declaration
                .variants
                .iter()
                .zip(&enumeration.payloads)
                .map(|(variant, payload)| VariantData {
                    name: variant.name.as_ref().map(|name| name.text.to_string()),
                    payload: match payload {
                        super::records::ResolvedPayload::Unit => VariantPayload::Unit,
                        super::records::ResolvedPayload::Positional(ty) => {
                            VariantPayload::Positional {
                                ty: ty.as_ref().map(ToString::to_string),
                            }
                        }
                        super::records::ResolvedPayload::Named(fields) => {
                            let names = match &variant.payload {
                                crate::ast::EnumPayload::Named(names) => names.as_slice(),
                                _ => &[],
                            };
                            VariantPayload::Named {
                                fields: names
                                    .iter()
                                    .zip(fields)
                                    .map(|(field, ty)| FieldData {
                                        name: field.name.as_ref().map(|name| name.text.to_string()),
                                        ty: ty.as_ref().map(ToString::to_string),
                                        mutable: false,
                                        has_default: false,
                                    })
                                    .collect(),
                            }
                        }
                    },
                })
                .collect(),
            methods: inherent_keys(self, keys, enumeration.key, CallableKind::Method),
            associated_functions: inherent_keys(
                self,
                keys,
                enumeration.key,
                CallableKind::AssociatedFunction,
            ),
        })
    }
}

fn inherent_keys(
    scope: &PackageScope,
    scope_keys: &ScopeKeys,
    owner: super::def_key::ItemKey,
    kind: CallableKind,
) -> Vec<CallableKey> {
    let mut members: Vec<_> = scope
        .inherent_indices(owner)
        .filter(|&index| {
            scope_keys
                .callables
                .get(index)
                .is_some_and(|key| key.kind == kind)
        })
        .map(|index| scope_keys.callables[index].clone())
        .collect();
    members.sort();
    members
}

fn is_self_receiver(function: &Function) -> bool {
    function.parameters.first().is_some_and(|parameter| {
        matches!(
            &parameter.external_label,
            ParameterLabel::Positional(label) if label.text.as_str() == "self"
        )
    })
}
