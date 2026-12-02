mod lower;

use std::ops::Range;

pub(super) use lower::lower;

#[derive(Debug, PartialEq, Eq)]
pub struct Text<'a> {
    pub text: &'a str,
    pub span: Range<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SourceFile<'a> {
    pub imports: Vec<ModuleImport<'a>>,
    pub functions: Vec<Function<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ModuleImport<'a> {
    pub span: Range<usize>,
    pub module: Range<usize>,
    pub path: Vec<Text<'a>>,
    pub members: Vec<Text<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Function<'a> {
    pub span: Range<usize>,
    pub public: bool,
    pub name: Option<Text<'a>>,
    pub type_parameters: Vec<Text<'a>>,
    pub parameters: Vec<Parameter<'a>>,
    pub return_type: Option<Text<'a>>,
    pub body: Option<Block<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Parameter<'a> {
    pub span: Range<usize>,
    pub external_label: ParameterLabel<'a>,
    pub binding: Option<Text<'a>>,
    pub ty: Option<Text<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParameterLabel<'a> {
    Implicit,
    Positional(Text<'a>),
    Named(Text<'a>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Block<'a> {
    pub span: Range<usize>,
    pub statements: Vec<Statement<'a>>,
    pub tail: Option<Expr<'a>>,
    pub(crate) scope_end: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Statement<'a> {
    Let {
        span: Range<usize>,
        binding: Option<Text<'a>>,
        ty: Option<Text<'a>>,
        value: Option<Expr<'a>>,
    },
    Expression {
        span: Range<usize>,
        value: Option<Expr<'a>>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Expr<'a> {
    Name(Text<'a>),
    Integer(Text<'a>),
    Block(Box<Block<'a>>),
    Call {
        span: Range<usize>,
        callee: Option<Text<'a>>,
        type_arguments: Option<Vec<Text<'a>>>,
        arguments: Vec<Argument<'a>>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Argument<'a> {
    pub span: Range<usize>,
    pub label: Option<Text<'a>>,
    pub value: Option<Expr<'a>>,
}
