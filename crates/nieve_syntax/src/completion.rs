use std::{borrow::Cow, ops::Range};

/// What an identifier occurrence denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    ArgumentLabel,
    Attribute,
    Function,
    Operation,
    Parameter,
    Local,
    Module,
    Keyword,
    Reference,
    TypeParameter,
    Struct,
    Enum,
    TypeAlias,
    Trait,
    BuiltinType,
    Field,
    Constant,
    Diagnostic,
    Requirement,
}

pub struct Completion<'a> {
    pub name: Cow<'a, str>,
    pub signature: Cow<'a, str>,
    pub kind: SymbolKind,
    pub edit: Option<CompletionEdit>,
}

pub struct CompletionEdit {
    pub range: Range<usize>,
    pub replacement: String,
    pub snippet: Option<String>,
}
