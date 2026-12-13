//! Rewriting every byte position in an AST node.
//!
//! Analysis moves items into position-independent coordinates so that an edit inside one item
//! leaves the others equal. This visitor is the one place that knows where positions live.

use super::{
    AssociatedArgument, AttributeDeclaration, Constraint, Defer, DiagnosticDeclaration,
    EffectApplication, EffectSpec, ForLoop, ImplDeclaration, InnerAnnotation, Required,
    RequirementDeclaration, Trait, WhileLoop,
};
use std::ops::Range;

use super::{
    Annotation, AnnotationContent, Argument, Binding, Block, CollectionItem, Enum, EnumField,
    EnumPayload, EnumVariant, Expr, Field, Function, InherentImpl, Item, Literal, MatchArm,
    Operation, Parameter, ParameterLabel, Pattern, PatternArgument, PatternKind, SourceFile,
    Statement, Struct, Text, TypeDeclaration, TypeKind, TypeName,
};

/// Visit every byte position of a node, letting `map` replace it.
pub trait MapPositions {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize);
}

impl MapPositions for usize {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        *self = map(*self);
    }
}

impl MapPositions for Range<usize> {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        self.start = map(self.start);
        self.end = map(self.end);
    }
}

impl<T: MapPositions> MapPositions for Option<T> {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        if let Some(value) = self {
            value.map_positions(map);
        }
    }
}

impl<T: MapPositions> MapPositions for Vec<T> {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        for value in self {
            value.map_positions(map);
        }
    }
}

impl<T: MapPositions> MapPositions for Box<T> {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        (**self).map_positions(map);
    }
}

impl<A: MapPositions, B: MapPositions> MapPositions for (A, B) {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        self.0.map_positions(map);
        self.1.map_positions(map);
    }
}

macro_rules! fields {
    ($($ty:ty { $($field:ident),* })*) => {
        $(impl MapPositions for $ty {
            fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
                $(self.$field.map_positions(map);)*
            }
        })*
    };
}

fields! {
    Text { span }
    Literal { span }
    TypeName { span, kind }
    SourceFile {
        functions, structs, enums, constants, operations, inherent_impls, traits, impls, types,
        attributes, diagnostics, requirements, inner_annotations
    }
    Annotation { name, content }
    InnerAnnotation { span, annotation, arguments_end }
    AttributeDeclaration { header_end, name, type_parameters, parameters, return_type, body, annotations }
    Operation { name, annotations }
    DiagnosticDeclaration { span, name, annotations }
    RequirementDeclaration { span, name, ty, annotations }
    Required { name, pending }
    InherentImpl { span, type_parameters, target, functions, annotations }
    TypeDeclaration { name, parameters, constraints, target, annotations }
    Struct { span, name, type_parameters, fields, initializers, annotations }
    Enum { span, name, type_parameters, variants, annotations }
    EnumVariant { annotations, span, name, payload }
    EnumField { annotations, span, name, ty }
    Field { annotations, span, name, ty, default }
    Function {
        header_start, annotations, span, name, type_parameters, effect_parameters, parameters, return_type,
        error_type, effects, requires, constraints, body
    }
    EffectSpec { span, errors, projection, application }
    EffectApplication { operator, operand, requirement }
    Constraint { subject, bound }
    Trait { span, name, type_parameters, parents, associated_types, associated_effects, methods, annotations }
    ImplDeclaration {
        annotations, span, type_parameters, target, subject, constraints, associated_types, associated_effects, functions
    }
    Parameter { annotations, span, external_label, binding, ty, default }
    Block { statement_annotations, span, statements, tail, scope_end }
    Binding { annotations, span, name, ty, value, pattern, else_branch }
    Argument { span, label, value }
    CollectionItem { key, value }
    WhileLoop { span, label, condition, pattern, body }
    ForLoop { span, label, pattern, iterable, body }
    Defer { span, exit, body }
    MatchArm { annotations, span, pattern, guard, value }
    Pattern { span, kind, alias }
    PatternArgument { span, label, pattern }
}

impl MapPositions for AnnotationContent {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::String(value) => value.map_positions(map),
            Self::Arguments(arguments) => arguments.map_positions(map),
        }
    }
}

impl MapPositions for PatternKind {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Bind(name) | Self::Path(name) => name.map_positions(map),
            Self::Integer(value) | Self::String(value) => value.map_positions(map),
            Self::Constructor {
                name,
                arguments,
                arguments_span,
                ..
            } => {
                name.map_positions(map);
                arguments.map_positions(map);
                arguments_span.map_positions(map);
            }
            Self::Wildcard | Self::Unit | Self::Boolean(_) => {}
        }
    }
}

impl MapPositions for Item {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Function(item) => item.map_positions(map),
            Self::Struct(item) => item.map_positions(map),
            Self::Enum(item) => item.map_positions(map),
            Self::Constant(item) => item.map_positions(map),
            Self::Operation(item) => item.map_positions(map),
            Self::InherentImpl(item) => item.map_positions(map),
            Self::Trait(item) => item.map_positions(map),
            Self::Impl(item) => item.map_positions(map),
            Self::Type(item) => item.map_positions(map),
            Self::Attribute(item) => item.map_positions(map),
            Self::Diagnostic(item) => item.map_positions(map),
            Self::Requirement(item) => item.map_positions(map),
            Self::InnerAnnotation(item) => item.map_positions(map),
        }
    }
}

impl MapPositions for EnumPayload {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Unit => {}
            Self::Positional(ty) => ty.map_positions(map),
            Self::Named(fields) => fields.map_positions(map),
        }
    }
}

impl MapPositions for TypeKind {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::EffectApplication(application) => application.map_positions(map),
            Self::Named {
                name,
                arguments,
                associated,
            } => {
                name.map_positions(map);
                arguments.map_positions(map);
                associated.map_positions(map);
            }
            Self::Function {
                annotations,
                parameters,
                return_type,
                error_type,
                effects,
                requires,
            } => {
                annotations.map_positions(map);
                parameters.map_positions(map);
                return_type.map_positions(map);
                error_type.map_positions(map);
                effects.map_positions(map);
                requires.map_positions(map);
            }
            Self::Union { members } => members.map_positions(map),
        }
    }
}

impl MapPositions for AssociatedArgument {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Type(ty) => ty.map_positions(map),
            Self::Effect(effects) => effects.map_positions(map),
        }
    }
}

impl MapPositions for ParameterLabel {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Implicit => {}
            Self::Positional(text) | Self::Named(text) => text.map_positions(map),
        }
    }
}

impl MapPositions for Statement {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Binding(binding) => binding.map_positions(map),
            Self::While(loop_) => loop_.map_positions(map),
            Self::For(loop_) => loop_.map_positions(map),
            Self::Defer(defer) => defer.map_positions(map),
            Self::Assignment {
                span,
                target,
                value,
            } => {
                span.map_positions(map);
                target.map_positions(map);
                value.map_positions(map);
            }
            Self::Expression { span, value } => {
                span.map_positions(map);
                value.map_positions(map);
            }
        }
    }
}

impl MapPositions for Expr {
    fn map_positions(&mut self, map: &mut dyn FnMut(usize) -> usize) {
        match self {
            Self::Name(text) => text.map_positions(map),
            Self::DefaultArgument(span) | Self::Unit(span) => span.map_positions(map),
            Self::Pipeline { span, left, stage } | Self::Compose { span, left, stage } => {
                span.map_positions(map);
                left.map_positions(map);
                stage.map_positions(map);
            }
            Self::Integer(literal)
            | Self::Float(literal)
            | Self::String(literal)
            | Self::Char(literal)
            | Self::Byte(literal)
            | Self::Bytes(literal)
            | Self::Boolean(literal) => literal.map_positions(map),
            Self::TypedLiteral {
                span,
                target,
                type_arguments,
                arguments,
            } => {
                span.map_positions(map);
                target.map_positions(map);
                type_arguments.map_positions(map);
                arguments.map_positions(map);
            }
            Self::TypedText {
                span,
                target,
                value,
            } => {
                span.map_positions(map);
                target.map_positions(map);
                value.map_positions(map);
            }
            Self::InterpolationText { span, literal, .. } => {
                // Hole offsets are relative to the literal, so they do not move with it.
                span.map_positions(map);
                literal.map_positions(map);
            }
            Self::Collection {
                span,
                target,
                entries: _,
                items,
            } => {
                span.map_positions(map);
                target.map_positions(map);
                items.map_positions(map);
            }
            Self::Block(block) => block.map_positions(map),
            Self::Lambda {
                annotations,
                span,
                parameters,
                body,
            } => {
                span.map_positions(map);
                annotations.map_positions(map);
                parameters.map_positions(map);
                body.map_positions(map);
            }
            Self::Dollar { span, kind: _ } => span.map_positions(map),
            Self::Call {
                span,
                callee,
                type_arguments,
                arguments,
            }
            | Self::PartialApply {
                span,
                callee,
                type_arguments,
                arguments,
            } => {
                span.map_positions(map);
                callee.map_positions(map);
                type_arguments.map_positions(map);
                arguments.map_positions(map);
            }
            Self::Field { span, base, name } => {
                span.map_positions(map);
                base.map_positions(map);
                name.map_positions(map);
            }
            Self::Construct { span, arguments } => {
                span.map_positions(map);
                arguments.map_positions(map);
            }
            Self::VariantShorthand {
                span,
                name,
                type_arguments,
                arguments,
            } => {
                span.map_positions(map);
                name.map_positions(map);
                type_arguments.map_positions(map);
                arguments.map_positions(map);
            }
            Self::Borrow { span, target } => {
                span.map_positions(map);
                target.map_positions(map);
            }
            Self::Jump {
                span, label, value, ..
            } => {
                span.map_positions(map);
                label.map_positions(map);
                value.map_positions(map);
            }
            Self::Match {
                span,
                scrutinee,
                arms,
            } => {
                span.map_positions(map);
                scrutinee.map_positions(map);
                arms.map_positions(map);
            }
            Self::If {
                span,
                condition,
                pattern,
                then_branch,
                else_branch,
            } => {
                span.map_positions(map);
                condition.map_positions(map);
                pattern.map_positions(map);
                then_branch.map_positions(map);
                else_branch.map_positions(map);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MapPositions;

    #[test]
    fn every_position_is_visited() {
        let source = "#![scope::import(a::b, members: [c])]\n\
            const LIMIT = 3;\n\
            pub struct Point { x: Int = 1\n init(_ v: Int) { Point(x: v) } }\n\
            pub enum Slot<T> { Empty, Filled(T), Moved { x: Int, y: Int }, }\n\
            impl Point { function origin() -> Point { Point(x: 0) } function offset(self) -> Int { self.x } }\n\
            function f<T>(label value: T, n: Int = 2) -> T throws E { let y = [1, 2]; p.offset(); if true { value } else { value } |> g($$) }\n\
            type Errors = A | B;\n\
            function apply(_ action: function(to name: String) -> String throws Errors) -> Int { users.filter { $0 }; { a, b -> a }; $; $$; $1 }\n";
        let parsed = crate::parse(source).unwrap();
        let ast = parsed.ast(source);
        let mut shifted = ast.clone();
        shifted.map_positions(&mut |position| position + 1000);
        assert_ne!(shifted, ast);
        let mut minimum = usize::MAX;
        shifted.map_positions(&mut |position| {
            minimum = minimum.min(position);
            position
        });
        assert!(minimum >= 1000);
        shifted.map_positions(&mut |position| position - 1000);
        assert_eq!(shifted, ast);
    }
}
