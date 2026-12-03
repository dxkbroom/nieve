mod lower;

use std::ops::Range;

pub(super) use lower::lower;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text<'a> {
    pub text: &'a str,
    pub span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeName<'a> {
    pub name: Text<'a>,
    pub span: Range<usize>,
    pub arguments: Vec<TypeName<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SourceFile<'a> {
    pub imports: Vec<ModuleImport<'a>>,
    pub functions: Vec<Function<'a>>,
    pub structs: Vec<Struct<'a>>,
    pub constants: Vec<Binding<'a>>,
    pub collection_impls: Vec<CollectionImpl<'a>>,
    pub operations: Vec<Operation<'a>>,
    pub operation_impls: Vec<OperationImpl<'a>>,
    pub activations: Vec<ModuleImport<'a>>,
    pub exports: Vec<ModuleImport<'a>>,
    pub literal_defaults: Option<(Text<'a>, Text<'a>)>,
    pub types: Vec<TypeDeclaration<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation<'a> {
    pub markdown: bool,
    pub name: Text<'a>,
    pub content: Text<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Operation<'a> {
    pub name: Text<'a>,
    pub public: bool,
    pub annotations: Vec<Annotation<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct OperationImpl<'a> {
    pub name: Text<'a>,
    pub target: TypeName<'a>,
    pub functions: Vec<Function<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TypeDeclaration<'a> {
    pub name: Text<'a>,
    pub parameters: Vec<Text<'a>>,
    pub target: Option<TypeName<'a>>,
    pub annotations: Vec<Annotation<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CollectionImpl<'a> {
    pub trait_name: Text<'a>,
    pub target: Text<'a>,
    pub associated_types: Vec<(Text<'a>, TypeName<'a>)>,
    pub constructor: Function<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ModuleImport<'a> {
    pub span: Range<usize>,
    pub module: Range<usize>,
    pub path: Vec<Text<'a>>,
    pub members: Vec<Text<'a>>,
    pub types: bool,
    pub alias: Option<Text<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Struct<'a> {
    pub span: Range<usize>,
    pub public: bool,
    pub name: Option<Text<'a>>,
    pub fields: Vec<Field<'a>>,
    pub initializers: Vec<Function<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub span: Range<usize>,
    pub name: Option<Text<'a>>,
    pub ty: Option<TypeName<'a>>,
    pub mutable: bool,
    pub default: Option<Expr<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function<'a> {
    pub header_start: usize,
    pub annotations: Vec<Annotation<'a>>,
    pub span: Range<usize>,
    pub public: bool,
    pub name: Option<Text<'a>>,
    pub type_parameters: Vec<Text<'a>>,
    pub parameters: Vec<Parameter<'a>>,
    pub return_type: Option<TypeName<'a>>,
    pub error_type: Option<TypeName<'a>>,
    pub body: Option<Block<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter<'a> {
    pub span: Range<usize>,
    pub external_label: ParameterLabel<'a>,
    pub binding: Option<Text<'a>>,
    pub ty: Option<TypeName<'a>>,
    pub default: Option<Expr<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParameterLabel<'a> {
    Implicit,
    Positional(Text<'a>),
    Named(Text<'a>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block<'a> {
    pub span: Range<usize>,
    pub statements: Vec<Statement<'a>>,
    pub tail: Option<Expr<'a>>,
    pub(crate) scope_end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    Let,
    Var,
    Const,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding<'a> {
    pub span: Range<usize>,
    pub kind: BindingKind,
    pub name: Option<Text<'a>>,
    pub ty: Option<TypeName<'a>>,
    pub value: Option<Expr<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement<'a> {
    Binding(Binding<'a>),
    Assignment {
        span: Range<usize>,
        target: Option<Expr<'a>>,
        value: Option<Expr<'a>>,
    },
    Expression {
        span: Range<usize>,
        value: Option<Expr<'a>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr<'a> {
    Name(Text<'a>),
    DefaultArgument(Range<usize>),
    Pipeline {
        span: Range<usize>,
        left: Box<Expr<'a>>,
        stage: Box<Expr<'a>>,
    },
    Integer(Text<'a>),
    Float(Text<'a>),
    String(Text<'a>),
    NumericLiteral {
        span: Range<usize>,
        target: Text<'a>,
        value: Text<'a>,
        fractional: bool,
    },
    Collection {
        span: Range<usize>,
        target: Option<TypeName<'a>>,
        entries: bool,
        items: Vec<CollectionItem<'a>>,
    },
    Boolean(Text<'a>),
    Block(Box<Block<'a>>),
    Call {
        span: Range<usize>,
        callee: Option<Text<'a>>,
        type_arguments: Option<Vec<TypeName<'a>>>,
        arguments: Vec<Argument<'a>>,
    },
    Field {
        span: Range<usize>,
        base: Box<Expr<'a>>,
        name: Text<'a>,
    },
    Construct {
        span: Range<usize>,
        arguments: Vec<Argument<'a>>,
    },
    If {
        span: Range<usize>,
        condition: Box<Expr<'a>>,
        then_branch: Box<Block<'a>>,
        else_branch: Option<Box<Block<'a>>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument<'a> {
    pub span: Range<usize>,
    pub label: Option<Text<'a>>,
    pub value: Option<Expr<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionItem<'a> {
    pub key: Option<Expr<'a>>,
    pub value: Expr<'a>,
}
