//! Signatures and struct shapes read from a [`PackageScope`], as plain comparable values.
//!
//! These are what other code needs to know about a callable or struct without its body: when a
//! body changes they stay equal, so queries built on them are not re-run.

use super::resolve::PackageScope;

/// A declared callable's signature. Types are rendered as source text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionSignature {
    /// The name, or `None` for a declaration missing one.
    pub name: Option<String>,
    /// The index of the declaring file among the package's inputs.
    pub file: usize,
    pub public: bool,
    pub type_parameters: Vec<String>,
    pub parameters: Vec<ParameterSignature>,
    pub return_type: Option<String>,
    /// The declared `throws` type.
    pub error_type: Option<String>,
    /// For an initializer, the index of the struct it initializes.
    pub initializer_of: Option<usize>,
    /// The declared function type, such as `function(Int, Int) -> Int throws InvalidRange`.
    /// Unknown types render as `?`; errors are only those named by `throws`.
    pub declared_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParameterSignature {
    pub label: Option<String>,
    pub binding: Option<String>,
    pub ty: Option<String>,
    pub has_default: bool,
}

/// A struct's name and fields, in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StructData {
    pub name: String,
    pub file: usize,
    pub public: bool,
    pub fields: Vec<FieldData>,
    /// The indices of its custom initializers among the package's callables.
    pub initializers: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldData {
    pub name: Option<String>,
    pub ty: Option<String>,
    pub mutable: bool,
    pub has_default: bool,
}

impl PackageScope {
    /// The number of structs, which is the range of struct indices.
    pub(crate) fn struct_count(&self) -> usize {
        self.records.len()
    }

    /// The signature of declared callable `index`.
    pub(crate) fn function_signature(&self, index: usize) -> Option<FunctionSignature> {
        let (file, declaration, owner) = self.declarations.get(index)?;
        let function = &self.functions[index];
        Some(FunctionSignature {
            name: declaration.name.as_ref().map(|name| name.text.to_string()),
            file: *file,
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
                })
                .collect(),
            return_type: function.return_type.as_ref().map(ToString::to_string),
            error_type: function.error_type.as_ref().map(ToString::to_string),
            initializer_of: *owner,
            declared_type: self
                .function_type(index, self.declared_effects(index))
                .to_string(),
        })
    }

    /// The name and fields of struct `index`.
    pub(crate) fn struct_data(&self, index: usize) -> Option<StructData> {
        let record = self.records.get(index)?;
        let builder = &self.functions[record.builder];
        Some(StructData {
            name: record.declaration.name.as_ref()?.text.to_string(),
            file: record.file,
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
                .map(|(position, _)| position)
                .collect(),
        })
    }
}
