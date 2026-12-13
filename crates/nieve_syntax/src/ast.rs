//! An owned AST lowered from the tree-sitter tree.
//!
//! Nodes own their data: identifiers are interned [`Name`]s and raw syntax text (literals,
//! documentation) is a [`SmolStr`], so nothing here borrows the source string.

mod lower;
mod positions;

use std::ops::Range;

pub use nieve_base::Name;
pub use smol_str::SmolStr;

pub(super) use lower::lower;
pub use positions::MapPositions;

/// An identifier occurrence: its interned name and where it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub text: Name,
    pub span: Range<usize>,
}

/// Raw syntax text that is not a name, such as a literal or documentation content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub text: SmolStr,
    pub span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeName {
    pub span: Range<usize>,
    pub kind: TypeKind,
}

/// A written type: a path, a `function(...)` type, or a `|` union.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeKind {
    EffectApplication(EffectApplication),
    Named {
        name: Text,
        arguments: Vec<TypeName>,
        associated: Vec<(Text, AssociatedArgument)>,
    },
    Function {
        annotations: Vec<Annotation>,
        parameters: Vec<Parameter>,
        return_type: Option<Box<TypeName>>,
        error_type: Option<Box<TypeName>>,
        effects: Option<Box<EffectSpec>>,
        requires: Vec<Required>,
    },
    Union {
        members: Vec<TypeName>,
    },
}

impl TypeName {
    pub fn named(&self) -> Option<(&Text, &[TypeName])> {
        match &self.kind {
            TypeKind::Named {
                name, arguments, ..
            } => Some((name, arguments)),
            TypeKind::Function { .. } | TypeKind::Union { .. } | TypeKind::EffectApplication(_) => {
                None
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssociatedArgument {
    Type(TypeName),
    Effect(EffectSpec),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectSpec {
    pub span: Range<usize>,
    pub suspends: bool,
    pub errors: Option<TypeName>,
    pub projection: Option<Text>,
    pub application: Option<EffectApplication>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectApplication {
    pub operator: Text,
    pub operand: Text,
    /// Second operand of `satisfy(E, requirement)`.
    pub requirement: Option<Text>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraint {
    pub subject: Text,
    pub bound: TypeName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trait {
    pub span: Range<usize>,
    pub name: Text,
    pub public: bool,
    pub type_parameters: Vec<Text>,
    pub parents: Vec<TypeName>,
    pub associated_types: Vec<(Text, Option<TypeName>)>,
    pub associated_effects: Vec<Text>,
    pub methods: Vec<Function>,
    pub annotations: Vec<Annotation>,
}

/// `impl Subject for Target { ... }`. Name resolution decides whether the subject is a trait or
/// an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImplDeclaration {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub public: bool,
    pub type_parameters: Vec<Text>,
    pub target: TypeName,
    pub subject: TypeName,
    pub constraints: Vec<Constraint>,
    pub associated_types: Vec<(Text, TypeName)>,
    pub associated_effects: Vec<(Text, Option<EffectSpec>)>,
    pub functions: Vec<Function>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceFile {
    pub functions: Vec<Function>,
    pub structs: Vec<Struct>,
    pub enums: Vec<Enum>,
    pub constants: Vec<Binding>,
    pub operations: Vec<Operation>,
    pub inherent_impls: Vec<InherentImpl>,
    pub traits: Vec<Trait>,
    pub impls: Vec<ImplDeclaration>,
    pub types: Vec<TypeDeclaration>,
    pub attributes: Vec<AttributeDeclaration>,
    pub diagnostics: Vec<DiagnosticDeclaration>,
    pub requirements: Vec<RequirementDeclaration>,
    pub inner_annotations: Vec<InnerAnnotation>,
}

/// One top-level syntax item, with spans in the caller's coordinate system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Function(Box<Function>),
    Struct(Struct),
    Enum(Enum),
    Constant(Binding),
    Operation(Operation),
    InherentImpl(InherentImpl),
    Trait(Trait),
    Impl(ImplDeclaration),
    Type(TypeDeclaration),
    Attribute(AttributeDeclaration),
    Diagnostic(DiagnosticDeclaration),
    Requirement(RequirementDeclaration),
    InnerAnnotation(InnerAnnotation),
}

impl Item {
    /// Lower one direct child of a file's parse tree to an AST with item-relative spans.
    pub fn from_node(node: tree_sitter::Node<'_>, source: &str) -> Option<Self> {
        let mut item = lower::lower_item(node, source)?;
        item.map_positions(&mut |position| position - node.start_byte());
        Some(item)
    }
}

impl SourceFile {
    /// Append an item in source order.
    pub fn push_item(&mut self, item: Item) {
        match item {
            Item::Function(item) => self.functions.push(*item),
            Item::Struct(item) => self.structs.push(item),
            Item::Enum(item) => self.enums.push(item),
            Item::Constant(item) => self.constants.push(item),
            Item::Operation(item) => self.operations.push(item),
            Item::InherentImpl(item) => self.inherent_impls.push(item),
            Item::Trait(item) => self.traits.push(item),
            Item::Impl(item) => self.impls.push(item),
            Item::Type(item) => self.types.push(item),
            Item::Attribute(item) => self.attributes.push(item),
            Item::Diagnostic(item) => self.diagnostics.push(item),
            Item::Requirement(item) => self.requirements.push(item),
            Item::InnerAnnotation(item) => self.inner_annotations.push(item),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    pub name: Text,
    pub content: AnnotationContent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InnerAnnotation {
    pub span: Range<usize>,
    pub annotation: Annotation,
    pub arguments_end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeDeclaration {
    pub header_end: usize,
    pub name: Text,
    pub public: bool,
    pub type_parameters: Vec<Text>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeName>,
    pub body: Option<Block>,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnotationContent {
    String(Literal),
    Arguments(Vec<Argument>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub name: Text,
    pub public: bool,
    pub annotations: Vec<Annotation>,
}

/// `diagnostic name;`: a diagnostic code with its documentation and default level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticDeclaration {
    pub span: Range<usize>,
    pub name: Text,
    pub public: bool,
    pub annotations: Vec<Annotation>,
}

/// `requirement name: Type;`: a named contextual dependency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequirementDeclaration {
    pub span: Range<usize>,
    pub name: Text,
    pub public: bool,
    pub ty: TypeName,
    pub annotations: Vec<Annotation>,
}

/// One entry in a `requires` clause, optionally carrying pending effects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Required {
    pub name: Text,
    pub pending: Option<EffectSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeDeclaration {
    pub name: Text,
    pub public: bool,
    pub parameters: Vec<Text>,
    pub constraints: Vec<Constraint>,
    pub target: Option<TypeName>,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InherentImpl {
    pub span: Range<usize>,
    pub public: bool,
    pub type_parameters: Vec<Text>,
    pub target: TypeName,
    pub functions: Vec<Function>,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Struct {
    pub span: Range<usize>,
    pub annotations: Vec<Annotation>,
    pub public: bool,
    pub name: Option<Text>,
    pub type_parameters: Vec<Text>,
    pub fields: Vec<Field>,
    pub initializers: Vec<Function>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enum {
    pub span: Range<usize>,
    pub annotations: Vec<Annotation>,
    pub public: bool,
    pub name: Option<Text>,
    pub type_parameters: Vec<Text>,
    pub variants: Vec<EnumVariant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariant {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub name: Option<Text>,
    pub payload: EnumPayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnumPayload {
    Unit,
    Positional(Option<TypeName>),
    Named(Vec<EnumField>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumField {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub name: Option<Text>,
    pub ty: Option<TypeName>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub public: bool,
    pub name: Option<Text>,
    pub ty: Option<TypeName>,
    pub mutable: bool,
    pub default: Option<Expr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallablePhase {
    Runtime,
    Literal,
    Loader,
    Searcher,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub phase: CallablePhase,
    pub header_start: usize,
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub public: bool,
    pub name: Option<Text>,
    pub type_parameters: Vec<Text>,
    pub effect_parameters: Vec<Text>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<TypeName>,
    pub error_type: Option<TypeName>,
    pub effects: Option<EffectSpec>,
    pub requires: Vec<Required>,
    pub constraints: Vec<Constraint>,
    pub body: Option<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub mutable: bool,
    pub external_label: ParameterLabel,
    pub binding: Option<Text>,
    pub ty: Option<TypeName>,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParameterLabel {
    Implicit,
    Positional(Text),
    Named(Text),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub statement_annotations: Vec<(Range<usize>, Vec<Annotation>)>,
    pub span: Range<usize>,
    pub statements: Vec<Statement>,
    pub tail: Option<Expr>,
    pub scope_end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    Let,
    Var,
    Const,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub kind: BindingKind,
    pub public: bool,
    pub name: Option<Text>,
    pub ty: Option<TypeName>,
    pub value: Option<Expr>,
    pub pattern: Option<Pattern>,
    pub else_branch: Option<Box<Block>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Statement {
    Binding(Binding),
    While(WhileLoop),
    For(ForLoop),
    Defer(Defer),
    Assignment {
        span: Range<usize>,
        target: Option<Expr>,
        value: Option<Expr>,
    },
    Expression {
        span: Range<usize>,
        value: Option<Expr>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Defer {
    pub span: Range<usize>,
    pub exit: Option<Text>,
    pub body: Box<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhileLoop {
    pub span: Range<usize>,
    pub label: Option<Text>,
    pub condition: Option<Expr>,
    pub pattern: Option<Pattern>,
    pub body: Box<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForLoop {
    pub span: Range<usize>,
    pub label: Option<Text>,
    pub pattern: Option<Pattern>,
    pub iterable: Option<Expr>,
    pub body: Box<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Break,
    Continue,
    Return,
    Give,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Name(Text),
    DefaultArgument(Range<usize>),
    Pipeline {
        span: Range<usize>,
        left: Box<Expr>,
        stage: Box<Expr>,
    },
    Compose {
        span: Range<usize>,
        left: Box<Expr>,
        stage: Box<Expr>,
    },
    Integer(Literal),
    Float(Literal),
    /// Any string form: `"..."`, a multiline string, or a raw string. The text keeps the prefix
    /// and the delimiters.
    String(Literal),
    /// One text part of an interpolated string. An interpolated string lowers to a block that
    /// builds it (see [`INTERPOLATION_LOCAL`]); each part refers to the whole literal, which the
    /// checker decodes once, and to its position among the parts. `first` marks the part that
    /// reports problems with the literal as a whole.
    InterpolationText {
        span: Range<usize>,
        literal: Literal,
        holes: Vec<Range<usize>>,
        index: usize,
        first: bool,
    },
    /// A char literal, `'c'`.
    Char(Literal),
    /// A byte literal, `b'c'`.
    Byte(Literal),
    /// A byte string, `b"..."` or raw `br"..."`.
    Bytes(Literal),
    TypedText {
        span: Range<usize>,
        target: TypeName,
        value: Literal,
    },
    TypedLiteral {
        span: Range<usize>,
        target: Text,
        type_arguments: Option<Vec<TypeName>>,
        arguments: Vec<Argument>,
    },
    Collection {
        span: Range<usize>,
        target: Option<TypeName>,
        entries: bool,
        items: Vec<CollectionItem>,
    },
    Boolean(Literal),
    Unit(Range<usize>),
    Block(Box<Block>),
    Lambda {
        annotations: Vec<Annotation>,
        span: Range<usize>,
        parameters: Vec<Parameter>,
        body: Box<Block>,
    },
    Dollar {
        span: Range<usize>,
        kind: DollarKind,
    },
    Call {
        span: Range<usize>,
        callee: Option<Box<Expr>>,
        type_arguments: Option<Vec<TypeName>>,
        arguments: Vec<Argument>,
    },
    /// A call whose arguments include one or more `$` holes. It specializes the
    /// callee instead of invoking it.
    PartialApply {
        span: Range<usize>,
        callee: Option<Box<Expr>>,
        type_arguments: Option<Vec<TypeName>>,
        arguments: Vec<Argument>,
    },
    Field {
        span: Range<usize>,
        base: Box<Expr>,
        name: Text,
    },
    Construct {
        span: Range<usize>,
        arguments: Vec<Argument>,
    },
    VariantShorthand {
        span: Range<usize>,
        name: Text,
        type_arguments: Option<Vec<TypeName>>,
        arguments: Option<Vec<Argument>>,
    },
    Borrow {
        span: Range<usize>,
        target: Box<Expr>,
    },
    Jump {
        span: Range<usize>,
        kind: JumpKind,
        label: Option<Text>,
        value: Option<Box<Expr>>,
    },
    Match {
        span: Range<usize>,
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    If {
        span: Range<usize>,
        condition: Box<Expr>,
        pattern: Option<Pattern>,
        then_branch: Box<Block>,
        else_branch: Option<Box<Block>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchArm {
    pub annotations: Vec<Annotation>,
    pub span: Range<usize>,
    pub pattern: Option<Pattern>,
    pub guard: Option<Expr>,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub span: Range<usize>,
    pub kind: PatternKind,
    pub alias: Option<Text>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternKind {
    Wildcard,
    Bind(Text),
    Path(Text),
    Unit,
    Boolean(bool),
    Integer(Literal),
    String(Literal),
    Constructor {
        name: Text,
        shorthand: bool,
        arguments: Option<Vec<PatternArgument>>,
        arguments_span: Option<Range<usize>>,
        arguments_open: bool,
        rest: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternArgument {
    pub span: Range<usize>,
    pub label: Option<Text>,
    pub pattern: Option<Pattern>,
}

/// Tokens in the dollar-sign family: `$`, `$$`, and `$n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DollarKind {
    Hole,
    Topic,
    Implicit(u32),
}

impl Block {
    /// Whether this block is a lowered interpolated string.
    pub fn is_interpolation(&self) -> bool {
        matches!(
            self.statements.first(),
            Some(Statement::Binding(Binding { name: Some(name), .. }))
                if name.text.as_str().starts_with(INTERPOLATION_LOCAL)
        )
    }
}

/// The prefix of the hidden builder local of a lowered interpolated string, followed by the
/// literal's start offset. Source cannot name it.
pub const INTERPOLATION_LOCAL: &str = "$interpolation";

/// The callee of a lowered `\(...)` hole.
pub const INTERPOLATE_CALLEE: &str = "nv::op::interpolate";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument {
    pub span: Range<usize>,
    pub label: Option<Text>,
    pub value: Option<Expr>,
}

impl Argument {
    pub fn is_partial_hole(&self) -> bool {
        self.value.as_ref().is_some_and(Expr::is_partial_hole)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionItem {
    pub key: Option<Expr>,
    pub value: Expr,
}

impl Expr {
    pub fn is_partial_hole(&self) -> bool {
        match self {
            Self::Borrow { target, .. } => target.is_partial_hole(),
            Self::Dollar {
                kind: DollarKind::Hole,
                ..
            } => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod compose_tests;
#[cfg(test)]
mod enum_tests;
#[cfg(test)]
mod lambda_tests;
#[cfg(test)]
mod partial_tests;
#[cfg(test)]
mod pipeline_tests;

#[cfg(test)]
mod tests {
    use super::{ParameterLabel, TypeKind};
    use crate::parse;
    use indoc::indoc;

    #[test]
    fn lowers_function_types_unions_and_aliases() {
        let source = indoc! {r#"
            type Errors = NetworkError | Timeout;

            function apply(
                _ action: function(_ id: Int) -> Int throws Errors,
                _ id: Int
            ) -> Int throws Errors {
                1
            }
        "#};
        let parsed = parse(source).unwrap();
        assert!(
            parsed.syntax_diagnostics().is_empty(),
            "{:?}",
            parsed.syntax_diagnostics()
        );
        let ast = parsed.ast(source);
        let alias = &ast.types[0];
        assert_eq!(alias.name.text.as_str(), "Errors");
        let TypeKind::Union { members } = &alias.target.as_ref().unwrap().kind else {
            panic!("alias target: {:?}", alias.target);
        };
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].named().unwrap().0.text.as_str(), "NetworkError");
        assert_eq!(members[1].named().unwrap().0.text.as_str(), "Timeout");

        let action = &ast.functions[0].parameters[0];
        let TypeKind::Function {
            parameters,
            return_type,
            error_type,
            ..
        } = &action.ty.as_ref().unwrap().kind
        else {
            panic!("parameter type: {:?}", action.ty);
        };
        assert!(matches!(
            parameters[0].external_label,
            ParameterLabel::Positional(_)
        ));
        assert_eq!(
            return_type
                .as_ref()
                .unwrap()
                .named()
                .unwrap()
                .0
                .text
                .as_str(),
            "Int"
        );
        assert_eq!(
            error_type
                .as_ref()
                .unwrap()
                .named()
                .unwrap()
                .0
                .text
                .as_str(),
            "Errors"
        );
    }

    #[test]
    fn does_not_parse_a_short_arrow_function_type() {
        let source = "function apply(_ action: (Int) -> Int, _ id: Int) -> Int { 1 }\n";
        let parsed = parse(source).unwrap();
        assert!(
            !parsed.syntax_diagnostics().is_empty(),
            "{}",
            parsed.pretty_tree(source)
        );
    }
}
