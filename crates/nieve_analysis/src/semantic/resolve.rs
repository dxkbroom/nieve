use nieve_base::Name;
use nieve_syntax::ProjectPermission;
mod annotation;
mod entity;
mod evaluation;
mod interpolation;
pub(crate) use annotation::{
    Attachment, AttributeCompletion, AttributeIndex, AttributeParameterCompletion, AttributeTarget,
    DeclarationInfo as AttributeDeclarationInfo, check_site_uses as check_attribute_uses,
    target_list,
};
pub(super) use evaluation::LiteralCall;
pub(crate) use evaluation::diagnostic as evaluation_diagnostic;
pub(crate) use evaluation::{AttributeCompilation, check_comptime_body, compile_literal_body};
mod collections;
mod control_flow;
mod defer;
pub(super) mod derive;
mod iteration;
mod mutation;
pub(super) mod narrowing;
mod patterns;
pub(crate) mod traits;

use std::sync::Arc;
use std::{borrow::Cow, ops::Range};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Mutex,
};

use crate::syntax::ast::{
    Argument, Binding, BindingKind, Block, DollarKind, Expr, Function, Literal, ParameterLabel,
    SourceFile, Statement, Text, TypeKind, TypeName,
};
use crate::{Code, Diagnostic, FileId, ast};

use super::model::{
    BodyKey, CallableParameter, CallableSignature, Declaration, DefKey, EnumVariantSymbol,
    FieldSymbol, FunctionInfo, FunctionKey, ItemKey, ItemKind, Local, Parameter, Reference,
    ResolvedCall, SemanticModel, SpannedName, SymbolKind,
};
use super::{
    CoreTypes, LangItem, OperationRole,
    builtins::LiteralDefault,
    contracts::{self, Contracts},
};
use super::{
    core,
    lang::CallableRole,
    module::{Modules, normalize},
    operations::{Candidates, Operations},
};

pub(super) type Families = HashMap<Name, Vec<usize>>;
use super::records::{self, Record, TypeLookup, TypeScope};
use super::source_text::{Input, SourceText};
use super::types::{EffectSet, FunctionParam, NominalType, Primitive, TraitType, Type};

use patterns::{PatternRequirement, PatternScope};

#[derive(PartialEq, Eq, Hash)]
pub(super) enum ShapeType {
    Builtin(Primitive),
    Parameter(usize),
    Struct(ItemKey, Vec<ShapeType>),
    Opaque(ItemKey, Vec<ShapeType>),
    Enum(ItemKey, Vec<ShapeType>),
    Other(Type),
    Applied(Primitive, Vec<ShapeType>),
    /// Two function types have the same shape when their parameters and results do; the
    /// errors they throw do not distinguish overloads.
    Function(Vec<(bool, ShapeType)>, Box<ShapeType>),
    Union(Vec<ShapeType>),
}

type CallShape = (usize, Vec<(Option<Name>, bool, Option<ShapeType>)>);

#[derive(Clone, Copy)]
struct CallSite<'call> {
    callee: &'call Text,
    span: &'call Range<usize>,
    arguments: &'call [Argument],
    argument_types: &'call [Option<Type>],
    contextual: bool,
    explicit_types: Option<&'call [Type]>,
}

#[derive(Clone, Copy, Default)]
struct LambdaInvocation {
    in_place: bool,
    infer_effects: bool,
    implicit_thunk: bool,
}

enum CallKind<'call> {
    Ordinary,
    Delegation,
    Operation(&'call Candidates),
}

pub(crate) trait Resolver: TypeLookup {
    fn in_derive(&self) -> bool {
        false
    }
    fn callback_effects(&self, _key: BodyKey) -> Option<EffectSet> {
        None
    }
    fn source_file(&self) -> usize;
    fn compile_time_callable(&self, function: &FunctionInfo) -> bool {
        function.has_compile_time_body()
    }
    fn evaluate_const(
        &self,
        expression: crate::eval::Expression,
    ) -> Result<crate::eval::Value, crate::eval::Error> {
        crate::eval::evaluate(&expression)
    }
    fn evaluate_literal(
        &self,
        _expression: crate::eval::Expression,
    ) -> Option<Result<crate::eval::Value, crate::eval::Error>> {
        None
    }
    fn check_attributes(
        &self,
        model: &mut SemanticModel,
        annotations: &[ast::Annotation],
        target: AttributeTarget,
    );
    fn literal_targets(&self, name: Name) -> Vec<BodyKey>;
    fn numeric_literal(&self, primitive: Primitive) -> Option<BodyKey>;
    fn default_text_literal(&self) -> Option<BodyKey>;
    fn default_char_literal(&self) -> Option<BodyKey>;
    fn default_bytes_literal(&self) -> Option<BodyKey>;
    fn prefixed_text_literals(&self, owner: MethodOwner) -> Vec<BodyKey>;
    fn attribute_family(&self, name: Name) -> &[Arc<AttributeDeclarationInfo>];
    fn attribute_names(&self) -> Vec<Name>;
    fn allows_compiler_attributes(&self, permission: ProjectPermission) -> bool;
    fn public_constant_reference(&self, name: Name) -> Option<DefKey>;
    fn module_reference(&self, path: Name) -> Option<FileId>;
    fn reference_module_name(&self, module: FileId) -> Option<Name>;
    fn parameter_reference(&self, name: Name) -> Option<DefKey>;
    fn requirement_reference(&self, name: Name) -> Option<DefKey>;
    fn requirement_type(&self, key: ItemKey) -> Option<&Type>;
    fn lang_type(&self, role: LangItem) -> Option<&Type>;
    fn function(&self, key: BodyKey) -> &FunctionInfo;
    fn contracts(&self, key: BodyKey) -> Contracts;
    fn mutable_fields(&self, key: ItemKey) -> Option<&[bool]>;
    /// Whether field `index` of `key` is visible in the current file (`pub` or same file).
    fn field_visible(&self, key: ItemKey, index: usize) -> bool;
    fn constant(&self, name: Name) -> Option<&(DefKey, Option<Type>)>;
    fn pattern_constant(&self, path: Name) -> Option<&(DefKey, Option<Type>)>;
    fn family(&self, name: Name) -> Option<Cow<'_, [BodyKey]>>;
    fn name(&self, name: Name) -> Option<Cow<'_, [BodyKey]>>;
    fn qualified(&self, module: &str, member: &str) -> Option<Vec<BodyKey>>;
    fn operation(&self, name: &str) -> Option<Candidates>;
    fn operation_role_name(&self, role: OperationRole) -> Option<Name>;
    fn enum_shape(&self, key: ItemKey) -> Option<records::EnumShape>;
    fn inherent_methods(&self, owner: MethodOwner, name: Name) -> Vec<BodyKey>;
    fn trait_method_names(&self, owner: ItemKey) -> Vec<Name>;
    fn trait_methods(&self, owner: ItemKey, name: Name) -> Vec<BodyKey>;
    fn trait_parents(&self, owner: ItemKey) -> Vec<Type>;
    fn associated_bound(&self, owner: ItemKey, name: Name) -> Option<Type>;
    fn declaring_trait(&self, method: BodyKey) -> Option<Arc<TraitType>>;
    fn trait_implementations(&self, receiver: &Type) -> Vec<traits::Conformance>;
    fn opaque_bounds(&self, key: ItemKey) -> Option<&traits::Bounds>;
}

pub(crate) struct PackageResolver<'s> {
    package: &'s PackageScope,
    file: usize,
    callable: Option<usize>,
    attribute_owner: Option<&'s FunctionInfo>,
    evaluator: Option<&'s crate::eval::Evaluate<'s>>,
    defer_attributes: bool,
    compiling: bool,
}

impl PackageResolver<'_> {
    fn types(&self) -> &TypeScope {
        self.callable
            .and_then(|function| self.package.implementation_scopes.get(&function))
            .unwrap_or(&self.package.types[self.file])
    }
}

impl TypeLookup for PackageResolver<'_> {
    fn contract_schema(&self) -> &contracts::Schema {
        self.types().contract_schema()
    }

    fn effect_owner(&self, name: Name) -> Option<ItemKey> {
        self.types().effect_owner(name)
    }

    fn effect_named(&self, name: Name) -> Option<&EffectSet> {
        self.callable
            .and_then(|index| self.package.functions.get(index))
            .and_then(|function| function.generic_effect(name))
            .or_else(|| self.types().effect_named(name))
    }

    fn type_named(&self, name: &str) -> Option<&Type> {
        self.types().type_named(name)
    }

    fn type_alias(&self, name: &str) -> Option<ItemKey> {
        self.types().type_alias(name)
    }

    fn builtin_alias(&self, name: &str) -> Option<&super::BuiltinTypeInfo> {
        self.types().builtin_alias(name)
    }

    fn requirement_key(&self, name: Name) -> Option<ItemKey> {
        match self.requirement_reference(name)? {
            DefKey::Item(key) => Some(key),
            _ => None,
        }
    }
}

impl Resolver for PackageResolver<'_> {
    fn source_file(&self) -> usize {
        self.file
    }

    fn compile_time_callable(&self, function: &FunctionInfo) -> bool {
        self.package.compile_time_callable(self.file, function)
    }

    fn evaluate_literal(
        &self,
        expression: crate::eval::Expression,
    ) -> Option<Result<crate::eval::Value, crate::eval::Error>> {
        self.evaluator.map(|evaluate| evaluate(expression))
    }

    fn evaluate_const(
        &self,
        expression: crate::eval::Expression,
    ) -> Result<crate::eval::Value, crate::eval::Error> {
        match self.evaluator {
            Some(evaluate) => evaluate(expression),
            None => crate::eval::evaluate(&expression),
        }
    }

    fn literal_targets(&self, name: Name) -> Vec<BodyKey> {
        self.package.literal_targets(self.file, name)
    }

    fn numeric_literal(&self, primitive: Primitive) -> Option<BodyKey> {
        self.package.numeric_literal(primitive)
    }

    fn default_text_literal(&self) -> Option<BodyKey> {
        self.package.default_text_literal()
    }

    fn default_char_literal(&self) -> Option<BodyKey> {
        self.package.default_char_literal()
    }

    fn default_bytes_literal(&self) -> Option<BodyKey> {
        self.package.default_bytes_literal()
    }

    fn prefixed_text_literals(&self, owner: MethodOwner) -> Vec<BodyKey> {
        self.package.prefixed_text_literals(self.file, owner)
    }

    fn check_attributes(
        &self,
        model: &mut SemanticModel,
        annotations: &[ast::Annotation],
        target: AttributeTarget,
    ) {
        if !annotations.is_empty() && self.defer_attributes {
            model
                .deferred_attributes
                .push((target, annotations.to_vec()));
        } else {
            let body = self
                .attribute_owner
                .or_else(|| self.callable.map(|index| &self.package.functions[index]))
                .map_or(BodyKey::File(FileId::new(self.file)), |function| {
                    function.body
                });
            annotation::check_site_uses(model, self, self.file, annotations, target, body);
        }
    }

    fn attribute_family(&self, name: Name) -> &[Arc<AttributeDeclarationInfo>] {
        self.package.attribute_family(self.file, name)
    }

    fn attribute_names(&self) -> Vec<Name> {
        self.package.attribute_names(self.file)
    }

    fn allows_compiler_attributes(&self, permission: ProjectPermission) -> bool {
        self.package
            .allows_compiler_attributes(self.file, permission)
    }

    fn public_constant_reference(&self, name: Name) -> Option<DefKey> {
        self.package.public_constant_reference(self.file, name)
    }

    fn module_reference(&self, path: Name) -> Option<FileId> {
        self.package.module_reference(self.file, path)
    }

    fn reference_module_name(&self, module: FileId) -> Option<Name> {
        self.package.reference_module_name(self.file, module)
    }

    fn parameter_reference(&self, name: Name) -> Option<DefKey> {
        self.attribute_owner
            .or_else(|| self.callable.map(|index| &self.package.functions[index]))?
            .parameter_reference(name)
    }

    fn requirement_reference(&self, name: Name) -> Option<DefKey> {
        let path = normalize(name.as_str());
        let (owner, member) = match path.rsplit_once("::") {
            Some((module, member)) => (self.package.modules.resolve(self.file, module)?, member),
            None => (self.file, path.as_str()),
        };
        let info = if owner == self.file {
            self.package.requirements.lookup(owner, Name::new(member))?
        } else {
            let info = self
                .package
                .requirements
                .in_module(owner, Name::new(member))?;
            info.public.then_some(info)?
        };
        Some(DefKey::Item(info.key))
    }

    fn requirement_type(&self, key: ItemKey) -> Option<&Type> {
        self.package.requirements.get(key).map(|info| &info.ty)
    }

    fn lang_type(&self, role: LangItem) -> Option<&Type> {
        self.package.lang_type(role)
    }

    fn function(&self, key: BodyKey) -> &FunctionInfo {
        &self.package.functions[self.package.callable_positions[&key]]
    }

    fn contracts(&self, key: BodyKey) -> Contracts {
        Contracts::from_declarations(&self.function(key).contracts)
    }

    fn mutable_fields(&self, key: ItemKey) -> Option<&[bool]> {
        self.package
            .record_by_key(key)
            .map(|record| record.mutable_fields.as_slice())
    }

    fn field_visible(&self, key: ItemKey, index: usize) -> bool {
        self.package.field_visible(key, index, self.file)
    }

    fn constant(&self, name: Name) -> Option<&(DefKey, Option<Type>)> {
        self.package.constants[self.file]
            .get(&name)
            .map(|constant| &constant.definition)
    }

    fn pattern_constant(&self, path: Name) -> Option<&(DefKey, Option<Type>)> {
        let qualified = normalize(path.as_str());
        let (module, member) = qualified.rsplit_once("::")?;
        let target = self.package.modules.resolve(self.file, module)?;
        let constant = self.package.constants[target].get(member)?;
        (target == self.file || constant.public).then_some(&constant.definition)
    }

    fn family(&self, name: Name) -> Option<Cow<'_, [BodyKey]>> {
        if self.compiling
            && let Some(family) = self.package.compile_family(self.file, None, name)
        {
            return Some(Cow::Owned(family));
        }
        self.package.families[self.file].get(&name).map(|indices| {
            Cow::Owned(
                indices
                    .iter()
                    .map(|&index| self.package.body_key(index))
                    .collect(),
            )
        })
    }

    fn name(&self, name: Name) -> Option<Cow<'_, [BodyKey]>> {
        if self.compiling
            && let Some(family) = self.package.compile_family(self.file, None, name)
        {
            return Some(Cow::Owned(family));
        }
        self.package.names[self.file].get(&name).map(|indices| {
            Cow::Owned(
                indices
                    .iter()
                    .map(|&index| self.package.body_key(index))
                    .collect(),
            )
        })
    }

    fn qualified(&self, module: &str, member: &str) -> Option<Vec<BodyKey>> {
        if self.compiling
            && let Some(family) =
                self.package
                    .compile_family(self.file, Some(Name::new(module)), Name::new(member))
        {
            return Some(family);
        }
        let target = self.package.modules.resolve(self.file, module)?;
        Some(
            self.package.families[target]
                .get(member)?
                .iter()
                .copied()
                .filter(|&index| {
                    self.package.function_files[index] == target
                        && (self.file == target || self.package.functions[index].public)
                })
                .map(|index| self.package.body_key(index))
                .collect(),
        )
    }

    fn operation_role_name(&self, role: OperationRole) -> Option<Name> {
        self.package.operation_role_name(role)
    }

    fn operation(&self, name: &str) -> Option<Candidates> {
        self.package.operations.candidates(
            self.file,
            name,
            &self.package.modules,
            &self.package.functions,
        )
    }

    fn enum_shape(&self, key: ItemKey) -> Option<records::EnumShape> {
        self.package
            .enumeration_by_key(key)
            .map(records::Enumeration::shape)
    }

    fn inherent_methods(&self, owner: MethodOwner, name: Name) -> Vec<BodyKey> {
        self.package.inherent_methods(self.file, owner, name)
    }

    fn trait_method_names(&self, owner: ItemKey) -> Vec<Name> {
        self.package.traits.method_names(owner)
    }

    fn trait_methods(&self, owner: ItemKey, name: Name) -> Vec<BodyKey> {
        self.package.traits.methods(owner, name)
    }

    fn trait_parents(&self, owner: ItemKey) -> Vec<Type> {
        self.package.traits.parents(owner)
    }

    fn associated_bound(&self, owner: ItemKey, name: Name) -> Option<Type> {
        self.package.traits.associated_bound(owner, name)
    }

    fn declaring_trait(&self, method: BodyKey) -> Option<Arc<TraitType>> {
        self.package.traits.declaring_trait(method)
    }

    fn trait_implementations(&self, receiver: &Type) -> Vec<traits::Conformance> {
        self.package
            .traits
            .implementations(receiver, self.file, &self.package.modules)
    }

    fn opaque_bounds(&self, key: ItemKey) -> Option<&traits::Bounds> {
        self.package.opaque_bounds(key)
    }
}

#[derive(Clone, Copy)]
struct Scope<'s> {
    resolver: &'s dyn Resolver,
    pipe: Option<&'s Option<Type>>,
    refinements: &'s [narrowing::Refinement],
}

impl Scope<'_> {
    fn operation(
        self,
        name: &str,
        receiver: Option<&Type>,
        caller: &FunctionInfo,
    ) -> Option<Candidates> {
        let mut candidates = self.resolver.operation(name)?;
        candidates.filter_receiver(receiver, self.resolver);
        // Prefer concrete operation overloads when they match. Use a `provided_by` trait
        // only when no overload accepts the receiver (e.g. a type parameter bound).
        if candidates.functions.is_empty()
            && let (Some(receiver), Some(provider), DefKey::Item(operation)) =
                (receiver, candidates.provided_by, candidates.operation)
        {
            let (methods, specialized) =
                self.dispatch_trait(receiver, operation.name, caller, Some(provider));
            candidates.functions.extend(methods);
            candidates.specialized = specialized;
        }
        if candidates.functions.is_empty()
            && let Some(receiver) = receiver
            && let (methods, specialized) = self.operation_bound_dispatch(receiver, name, caller)
            && !methods.is_empty()
        {
            candidates.functions = methods;
            candidates.specialized = specialized;
        }
        Some(candidates)
    }

    /// A `when T: add` (or other operation-name) bound supplies that operation for `T`.
    fn operation_bound_dispatch(
        self,
        receiver: &Type,
        name: &str,
        caller: &FunctionInfo,
    ) -> (Vec<BodyKey>, Vec<FunctionInfo>) {
        let Type::Parameter { index, .. } = receiver else {
            return (Vec::new(), Vec::new());
        };
        let operation = Name::new(name);
        if !caller.bounds.operation(*index, operation) {
            return (Vec::new(), Vec::new());
        }
        let Some(candidates) = self.resolver.operation(name) else {
            return (Vec::new(), Vec::new());
        };
        let Some(&key) = candidates.functions.first() else {
            return (Vec::new(), Vec::new());
        };
        let template = self.resolver.function(key);
        let Some(pattern) = template
            .parameters
            .first()
            .and_then(|parameter| parameter.ty.clone())
        else {
            return (Vec::new(), Vec::new());
        };
        let mut specialized = template.clone();
        let rewrite = |ty: &Type| rewrite_bound_receiver(ty, &pattern, receiver);
        for parameter in &mut specialized.parameters {
            parameter.ty = parameter.ty.as_ref().and_then(rewrite);
        }
        specialized.return_type = specialized.return_type.as_ref().and_then(rewrite);
        specialized.error_type = specialized.error_type.as_ref().and_then(rewrite);
        (vec![key], vec![specialized])
    }
}

fn rewrite_bound_receiver(ty: &Type, pattern: &Type, receiver: &Type) -> Option<Type> {
    if ty == pattern {
        return Some(receiver.clone());
    }
    match ty {
        Type::Applied(name, args) => Some(Type::Applied(
            *name,
            args.iter()
                .map(|arg| rewrite_bound_receiver(arg, pattern, receiver))
                .collect::<Option<_>>()?,
        )),
        Type::Struct(shape) | Type::Enum(shape) | Type::Opaque(shape) => Some(
            ty.with_nominal_arguments(
                shape
                    .arguments
                    .iter()
                    .map(|arg| rewrite_bound_receiver(arg, pattern, receiver))
                    .collect::<Option<_>>()?,
            ),
        ),
        Type::Union(members) => Some(Type::union(
            members
                .iter()
                .map(|member| rewrite_bound_receiver(member, pattern, receiver))
                .collect::<Option<Vec<_>>>()?,
        )),
        _ => Some(ty.clone()),
    }
}

struct Functions<'s> {
    resolver: &'s dyn Resolver,
    specialized: &'s [FunctionInfo],
}

impl std::ops::Index<BodyKey> for Functions<'_> {
    type Output = FunctionInfo;

    fn index(&self, key: BodyKey) -> &Self::Output {
        self.specialized
            .iter()
            .find(|method| method.body == key)
            .unwrap_or_else(|| self.resolver.function(key))
    }
}

#[derive(Clone, Copy)]
struct Body<'s> {
    function: &'s FunctionInfo,
    parameters: usize,
    initializer_body: bool,
    pure: bool,
    unreachable: bool,
    loop_frame: Option<&'s control_flow::LoopFrame<'s>>,
    lambda: Option<&'s control_flow::LambdaFrame<'s>>,
    defer_depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MethodOwner {
    Item(ItemKey),
    Builtin(Primitive),
}

fn method_owner(ty: Option<&Type>) -> Option<MethodOwner> {
    match ty? {
        Type::Builtin(primitive) | Type::Applied(primitive, _) => {
            Some(MethodOwner::Builtin(*primitive))
        }
        Type::Opaque(shape) => Some(MethodOwner::Item(shape.key)),
        nominal => inherent_owner(Some(nominal)).map(MethodOwner::Item),
    }
}

fn field_signature(name: Name, ty: &Type, mutable: bool) -> String {
    let kind = if mutable { "var" } else { "let" };
    format!("{kind} {name}: {ty}")
}

fn inherent_owner(ty: Option<&Type>) -> Option<ItemKey> {
    match ty? {
        Type::Struct(shape) | Type::Enum(shape) => Some(shape.key),
        _ => None,
    }
}

/// Whether `impl Subject for Target` contributes to an operation rather than implementing a
/// trait. A subject that names a type takes the trait path, which rejects non-trait types.
/// Operation bindings from imports and the prelude are only known later, so every other bare
/// path is an operation candidate and fails there if no operation answers to it.
fn names_operation(
    implementation: &ast::ImplDeclaration,
    types: &TypeScope,
    core: &CoreTypes,
) -> bool {
    let TypeKind::Named {
        name,
        arguments,
        associated,
    } = &implementation.subject.kind
    else {
        return false;
    };
    let normalized = normalize(name.text.as_str());
    arguments.is_empty()
        && associated.is_empty()
        && !implementation
            .type_parameters
            .iter()
            .any(|parameter| parameter.text == name.text)
        && types.type_named(&normalized).is_none()
        && types.builtin_alias(&normalized).is_none()
        && core.info(&normalized).is_none()
}

pub(crate) fn empty_model(core: &Arc<CoreTypes>) -> SemanticModel {
    SemanticModel {
        deferred_attributes: Vec::new(),
        derive: None,
        opaque_type_uses: Vec::new(),
        literal_calls: HashMap::new(),
        hooked_expression: None,
        entity_values: HashMap::new(),
        doc_attribute: None,
        visible_attributes: Vec::new(),
        attribute_values: Vec::new(),
        declarations: Vec::new(),
        documentation: HashMap::new(),
        documentation_sources: Vec::new(),
        provenance: HashMap::new(),
        references: Vec::new(),
        import_members: Vec::new(),
        diagnostics: Vec::new(),
        locals: Vec::new(),
        calls: Vec::new(),
        callable_applications: Vec::new(),
        callable_values: Vec::new(),
        visible_callables: Vec::new(),
        operations: Vec::new(),
        visible_structs: Vec::new(),
        effect_completions: Vec::new(),
        member_methods: Vec::new(),
        record_expressions: Vec::new(),
        field_signatures: Vec::new(),
        enum_shorthands: Vec::new(),
        enum_variants: HashMap::new(),
        jump_labels: Vec::new(),
        match_patterns: Vec::new(),
        pattern_fields: Vec::new(),
        refinement_calls: Vec::new(),
        place_writes: Vec::new(),
        lambda_bodies: Vec::new(),
        block_cutoffs: Vec::new(),
        lambda_gives: Vec::new(),
        crossed_lambdas: Vec::new(),
        cleanup_scopes: Vec::new(),
        fields: Default::default(),
        methods: Default::default(),
        callable_signatures: HashMap::new(),
        hole_signatures: Vec::new(),
        effects: Vec::new(),
        in_place_effects: Vec::new(),
        function_uses: Vec::new(),
        requirement_uses: Vec::new(),
        inferred_throws: Vec::new(),
        call_fixes: Vec::new(),
        core: Arc::clone(core),
    }
}

pub(crate) fn resolve_deferred_attributes(
    body: &SemanticModel,
    file: usize,
    resolver: &dyn Resolver,
    owner: BodyKey,
) -> SemanticModel {
    let mut model = empty_model(&body.core);
    for (target, annotations) in &body.deferred_attributes {
        check_attribute_uses(&mut model, resolver, file, annotations, *target, owner);
    }
    model
}

pub(crate) fn infer_callable(
    core: &Arc<CoreTypes>,
    locals: &[Local],
    key: BodyKey,
    block: &Block,
    resolver: &dyn Resolver,
) -> SemanticModel {
    infer_declared_body(core, locals, resolver.function(key), block, resolver)
}

fn infer_declared_body(
    core: &Arc<CoreTypes>,
    locals: &[Local],
    function: &FunctionInfo,
    block: &Block,
    resolver: &dyn Resolver,
) -> SemanticModel {
    let mut model = empty_model(core);
    if resolver.in_derive() {
        model.derive = Some(Box::default());
    }
    model.locals.extend_from_slice(locals);
    let body = Body {
        function,
        parameters: function.parameters.len(),
        initializer_body: function.owner.is_some(),
        pure: false,
        unreachable: false,
        loop_frame: None,
        lambda: None,
        defer_depth: 0,
    };
    let scope = Scope {
        resolver,
        pipe: None,
        refinements: &[],
    };
    let actual = model.resolve_block(block, body, scope, function.return_type.as_ref());
    if let (Some(expected), Some(actual)) = (function.return_type.as_ref(), actual) {
        let actual = actual.fill_holes_from(expected);
        if !scope.accepts(&actual, expected, function) {
            model.report(
                Code::ReturnType,
                format!("expected `{expected}`, found `{actual}`"),
                block
                    .tail
                    .as_ref()
                    .map_or_else(|| block.span.clone(), expression_span),
            );
        }
    }
    for (ty, span, _) in std::mem::take(&mut model.opaque_type_uses) {
        model.check_opaque_bounds(&ty, span, scope, function);
    }
    model.locals.drain(..locals.len());
    model.refinement_calls.clear();
    model.place_writes.clear();
    model.lambda_gives.clear();
    model
}

fn empty_function(file: usize) -> FunctionInfo {
    let file = FileId::new(file);
    FunctionInfo {
        phase: ast::CallablePhase::Runtime,
        comptime: false,
        prefers_specific_overload: false,
        public: false,
        type_parameters: Vec::new(),
        effect_parameters: Vec::new(),
        parameters: Vec::new(),
        bindings: HashMap::new(),
        return_type: None,
        owner: None,
        definition: DefKey::Function(FunctionKey {
            attribute: false,
            file,
            name: Name::new(""),
            overload: usize::MAX,
        }),
        body: BodyKey::File(file),
        error_type: None,
        effect_clause: None,
        requires_clause: None,
        trait_effect_bound: None,
        bounds: traits::Bounds::default(),
        role: None,
        const_intrinsic: None,
        contracts: Vec::new(),
    }
}

fn check_defaults<'s>(
    declarations: &[(usize, &Function, Option<usize>)],
    records: &[Record],
    scope_for: impl Fn(usize, usize) -> PackageResolver<'s>,
    models: &mut [SemanticModel],
) {
    for (id, &(file, declaration, _)) in declarations.iter().enumerate() {
        let resolver = scope_for(file, id);
        let scope = Scope {
            resolver: &resolver,
            pipe: None,
            refinements: &[],
        };
        for (index, parameter) in declaration.parameters.iter().enumerate() {
            if let Some(default) = &parameter.default {
                models[file].check_default(
                    default,
                    resolver.function(resolver.package.body_key(id)),
                    index,
                    index,
                    scope,
                );
            }
        }
    }
    for record in records {
        let resolver = scope_for(record.file, record.builder);
        let scope = Scope {
            resolver: &resolver,
            pipe: None,
            refinements: &[],
        };
        let builder = scope.resolver.function(BodyKey::Item(record.key));
        for (index, field) in record.declaration.fields.iter().enumerate() {
            if let Some(default) = &field.default {
                models[record.file].check_default(default, builder, 0, index, scope);
            }
        }
    }
}

fn differs(expected: &Type, actual: &Type) -> bool {
    !actual.inhabits(expected)
}

fn call_errors(target: &super::effects::CallTarget, scope: Scope<'_>) -> Vec<Type> {
    let effects = target
        .value_errors
        .clone()
        .unwrap_or_else(|| super::effects::declared(scope.resolver.function(target.id)));
    target.apply_effects(&effects).iter().cloned().collect()
}

impl SemanticModel {
    fn applied_lang_enum(
        &mut self,
        scope: Scope<'_>,
        role: LangItem,
        arguments: Vec<Type>,
        span: &Range<usize>,
    ) -> Option<Type> {
        let Some(Type::Enum(shape)) = scope.resolver.lang_type(role) else {
            self.missing_lang_item(role, span.clone());
            return None;
        };
        Some(Type::Enum(Arc::new(NominalType {
            key: shape.key,
            arity: shape.arity,
            arguments: arguments.into(),
        })))
    }

    fn missing_lang_item(&mut self, role: LangItem, span: Range<usize>) {
        self.report(
            Code::LangItem,
            format!("missing bundled lang item `{}`", role.name()),
            span,
        );
    }
}

fn declared_function_type(function: &FunctionInfo, resolver: &dyn Resolver) -> Type {
    Type::function(
        function
            .parameters
            .iter()
            .map(|parameter| FunctionParam {
                mutable: parameter.mutable,
                label: parameter.label,
                binding: parameter.binding.as_ref().map(|binding| binding.text),
                ty: parameter.ty.clone().unwrap_or(Type::Hole),
                has_default: false,
            })
            .collect(),
        function.return_type.clone().unwrap_or(Type::Hole),
        resolver
            .callback_effects(function.body)
            .unwrap_or_else(|| super::effects::declared(function)),
    )
    .with_contracts(resolver.contracts(function.body))
}

fn escaping_function_message(error: &Type, expected: &Type) -> String {
    match expected {
        Type::Function(function) if function.effects.iter().next().is_some() => {
            format!("this function throws `{error}`, but the expected type allows `{expected}`")
        }
        _ => format!("this function throws `{error}`, but the expected type allows no errors"),
    }
}

/// Everything before bodies: modules, types, records, signatures, imports, operations,
/// constants and parameter defaults.
pub(crate) fn analyze_scope(
    files: &[Input<'_>],
    origins: &[super::module::ModuleOrigin],
    core_permissions: &[ProjectPermission],
    host_permissions: &HashMap<Arc<str>, Vec<ProjectPermission>>,
    core: &Arc<CoreTypes>,
    loaded: Option<&super::scope::LoadedImports>,
) -> (PackageScope, Vec<SemanticModel>) {
    let mut models: Vec<_> = files.iter().map(|_| empty_model(core)).collect();
    if let Some(imports) = loaded {
        let mut calls: Vec<_> = imports.iter().collect();
        calls.sort_unstable_by_key(|(location, _)| **location);
        for (&(file, _), import) in calls {
            models[file]
                .references
                .extend(import.call.references.iter().cloned());
            models[file].calls.extend(import.call.calls.iter().cloned());
        }
    }
    let modules = Modules::new(files, origins, core_permissions, host_permissions, loaded);
    let collected = records::collect(files, &modules, &mut models);
    let types = collected.scopes;
    super::attributes::collect(files, &modules, &types, &mut models);
    for (file, (ast, source)) in files.iter().enumerate() {
        models[file]
            .diagnostics
            .extend(modules.selections[file].diagnostics.iter().cloned());
        for (declaration, ty) in ast.types.iter().enumerate() {
            let Some(module) = modules.core_module(file) else {
                continue;
            };
            let allowed: Vec<_> = [
                ("compiler::primitive", ProjectPermission::Intrinsics),
                (super::lang::ATTRIBUTE, ProjectPermission::LangItems),
            ]
            .into_iter()
            .filter_map(|(name, permission)| {
                modules.has_permission(file, permission).then_some(name)
            })
            .collect();
            core::check_annotations(&ty.annotations, &allowed, &mut models[file]);
            let reference = match types[file].get(ty.name.text.as_str()) {
                Some(Type::EntityRef(_, key)) => Some(*key),
                Some(Type::Opaque(shape)) => Some(shape.key),
                _ => None,
            };
            let id = reference.map_or(
                DefKey::BuiltinType {
                    module,
                    declaration,
                },
                DefKey::Item,
            );
            let tail = source.tail(ty.name.span.start).unwrap_or_default();
            let header = tail.split_once(';').map_or(tail, |(header, _)| header);
            models[file].declarations.push(Declaration {
                id,
                span: ty.name.span.clone(),
                signature: format!("pub type {header};").into(),
                kind: if reference.is_some() {
                    SymbolKind::TypeAlias
                } else {
                    SymbolKind::BuiltinType
                },
            });
            if let Some(path) = &modules.names[file] {
                models[file]
                    .provenance
                    .insert(id, format!("`{path}::{}`", ty.name.text));
            }
        }
    }
    let mut operations = Operations::collect(files, &modules, &types, &mut models);
    super::lints::declare(files, &mut models);
    let mut requirements =
        super::requirements::Requirements::declare(files, &modules, &types, &mut models);
    requirements.resolve_imports(&modules, &mut models);
    let mut records = collected.records;
    let mut enumerations = collected.enumerations;
    let record_positions = collected.positions;
    let enum_positions = collected.enum_positions;
    records::resolve_payloads(&mut enumerations, &types, &mut models);
    let (mut declarations, mut paths): (Vec<_>, Vec<_>) = files
        .iter()
        .enumerate()
        .flat_map(|(file, (ast, _))| {
            ast.functions
                .iter()
                .enumerate()
                .map(move |(index, function)| ((file, function, None), NodePath::Function(index)))
        })
        .unzip();
    for (owner, record) in records.iter().enumerate() {
        let declaration = &files[record.file].0.structs[record.ordinal];
        declarations.extend(
            declaration
                .initializers
                .iter()
                .map(|init| (record.file, init, Some(owner))),
        );
    }
    let mut implementation_scopes = HashMap::new();
    let operation_impls: HashSet<(usize, usize)> = files
        .iter()
        .enumerate()
        .flat_map(|(file, (ast, _))| {
            let types = &types[file];
            ast.impls
                .iter()
                .enumerate()
                .filter(move |(_, implementation)| names_operation(implementation, types, core))
                .map(move |(ordinal, _)| (file, ordinal))
        })
        .collect();
    let mut operation_functions = HashMap::new();
    let mut operation_paths = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for (ordinal, implementation) in ast.impls.iter().enumerate() {
            if !operation_impls.contains(&(file, ordinal)) {
                continue;
            }
            for (slot, function) in implementation.functions.iter().enumerate() {
                let index = declarations.len();
                operation_functions.insert(index, (ordinal, implementation));
                operation_paths.insert(
                    index,
                    NodePath::OperationFunction {
                        implementation: ordinal,
                        index: slot,
                    },
                );
                let mut scope = types[file].clone();
                if let Some((name, arguments)) = implementation.target.named()
                    && arguments.is_empty()
                    && let Some(ty) = types[file]
                        .get(&normalize(name.text.as_str()))
                        .cloned()
                        .or_else(|| {
                            core.is_builtin_type(name.text.as_str())
                                .then(|| core.builtin_type(name.text.as_str()))
                                .flatten()
                        })
                {
                    scope.insert("Self".into(), ty);
                }
                implementation_scopes.insert(index, scope);
                declarations.push((file, function, None));
            }
        }
    }
    let mut inherent_functions = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for implementation in &ast.inherent_impls {
            let Some((name, _)) = implementation.target.named() else {
                models[file].report(
                    Code::InherentImpl,
                    "inherent methods can only be added to a type defined in this package".into(),
                    implementation.target.span.clone(),
                );
                continue;
            };
            let normalized = normalize(name.text.as_str());
            let nominal = types[file].get(&normalized);
            let primitive = modules
                .core_module(file)
                .and_then(|_| core.info(&normalized))
                .map(|info| info.primitive);
            let (owner, ty, type_file) = match (nominal, primitive) {
                (Some(Type::Struct(shape)), _) => {
                    let record = &records[record_positions[&shape.key]];
                    (MethodOwner::Item(shape.key), record.ty.clone(), record.file)
                }
                (Some(Type::Enum(enumeration)), _) => {
                    let enumeration = &enumerations[enum_positions[&enumeration.key]];
                    (
                        MethodOwner::Item(enumeration.key),
                        enumeration.ty.clone(),
                        enumeration.file,
                    )
                }
                (Some(Type::Opaque(_)), _) | (_, Some(_)) => {
                    let (method_owner, type_file) = match nominal {
                        Some(Type::Opaque(shape)) => {
                            (MethodOwner::Item(shape.key), shape.key.file.index())
                        }
                        _ => (
                            MethodOwner::Builtin(primitive.expect("primitive impl target")),
                            file,
                        ),
                    };
                    let parameters = implementation
                        .type_parameters
                        .iter()
                        .map(|param| param.text)
                        .collect::<Vec<_>>();
                    let binder = FunctionKey {
                        attribute: false,
                        file: FileId::new(file),
                        name: name.text,
                        overload: usize::MAX,
                    };
                    let Some(ty) = models[file].resolve_type(
                        &implementation.target,
                        &parameters,
                        Some(binder),
                        &types[file],
                    ) else {
                        continue;
                    };
                    (method_owner, ty, type_file)
                }
                _ => {
                    models[file].report(
                        Code::InherentImpl,
                        "inherent methods can only be added to a type defined in this package"
                            .into(),
                        name.span.clone(),
                    );
                    continue;
                }
            };
            if !modules.can_impl(file, type_file) {
                models[file].report(
                    Code::InherentImpl,
                    "an inherent impl must be in the same package as the type".into(),
                    name.span.clone(),
                );
                continue;
            }
            let mut scope = types[file].clone();
            scope.insert("Self".into(), ty);
            for function in &implementation.functions {
                let index = declarations.len();
                inherent_functions.insert(index, owner);
                implementation_scopes.insert(index, scope.clone());
                declarations.push((file, function, None));
            }
        }
    }
    let derived = derive::instantiate(files, &types, &modules, &mut models);
    let (trait_definitions, trait_impls, trait_functions, derived_paths) = traits::collect(
        files,
        &types,
        &modules,
        &mut models,
        &mut declarations,
        &mut implementation_scopes,
        &derived,
        &operation_impls,
    );
    let lang_items = super::lang::collect(files, &modules, &types, &mut models);
    let mut opaque_bounds = HashMap::new();
    let mut implementation_bounds = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for declaration in &ast.types {
            if declaration.constraints.is_empty() {
                continue;
            }
            let Some(Type::Opaque(shape)) = types[file].type_named(declaration.name.text.as_str())
            else {
                models[file].report(
                    Code::TraitBound,
                    "type declaration bounds require an opaque type".into(),
                    declaration.name.span.clone(),
                );
                continue;
            };
            let binder = FunctionKey {
                attribute: false,
                file: shape.key.file,
                name: shape.key.name,
                overload: usize::MAX,
            };
            let parameters = declaration
                .parameters
                .iter()
                .map(|name| name.text)
                .collect::<Vec<_>>();
            let bounds = traits::Bounds::resolve(
                &declaration.constraints,
                &parameters,
                binder,
                &mut models[file],
                &types[file],
                &lang_items,
            );
            opaque_bounds.insert(shape.key, bounds);
        }
        for (ordinal, declaration) in ast.impls.iter().enumerate() {
            if declaration.constraints.is_empty() || operation_impls.contains(&(file, ordinal)) {
                continue;
            }
            let binder = traits::implementation_binder(file, ordinal);
            let parameters = declaration
                .type_parameters
                .iter()
                .map(|name| name.text)
                .collect::<Vec<_>>();
            let mut context = empty_function(file);
            context.bounds = traits::Bounds::resolve(
                &declaration.constraints,
                &parameters,
                binder,
                &mut models[file],
                &types[file],
                &lang_items,
            );
            implementation_bounds.insert(binder, context);
        }
    }
    let mut names = vec![Families::new(); files.len()];
    let mut literals = HashMap::<(usize, Name), Vec<BodyKey>>::new();
    let mut resource_callables = HashMap::<(usize, Name), Vec<BodyKey>>::new();
    // Initializers take their struct's name; unnamed callables share the empty name.
    let function_keys =
        super::def_key::function_keys(declarations.iter().map(|&(file, function, owner)| {
            let name = owner
                .and_then(|owner| records[owner].declaration.name.as_ref())
                .or(function.name.as_ref())
                .map_or_else(|| Name::new(""), |name| name.text);
            (file, name)
        }));
    let mut functions: Vec<_> = declarations
        .iter()
        .enumerate()
        .map(|(index, &(file, function, owner))| {
            let name = owner
                .and_then(|owner| records[owner].declaration.name.as_ref())
                .or(function.name.as_ref());
            let intrinsics = modules.has_permission(file, ProjectPermission::Intrinsics);
            let top_level = owner.is_none()
                && !operation_functions.contains_key(&index)
                && !inherent_functions.contains_key(&index)
                && !trait_functions.contains(&index);
            if let Some(name) =
                name.filter(|_| top_level && function.phase == ast::CallablePhase::Literal)
            {
                literals
                    .entry((file, name.text))
                    .or_default()
                    .push(BodyKey::Function(function_keys[index]));
            }
            if let Some(name) = name.filter(|_| top_level
                && matches!(function.phase, ast::CallablePhase::Loader | ast::CallablePhase::Searcher))
            {
                resource_callables.entry((file, name.text)).or_default()
                    .push(BodyKey::Function(function_keys[index]));
            }
            if !top_level && function.phase != ast::CallablePhase::Runtime {
                models[file].report(
                    Code::CompileCallableOwner,
                    "compile-time callables must be declared at module scope".into(),
                    function
                        .name
                        .as_ref()
                        .map_or(function.span.clone(), |name| name.span.clone()),
                );
            }
            if let Some(name) = name.filter(|_| {
                !(intrinsics && core::is_contract_constructor(function))
                    && !operation_functions.contains_key(&index)
                    && !inherent_functions.contains_key(&index)
                    && !trait_functions.contains(&index)
                    && function.phase == ast::CallablePhase::Runtime
            }) {
                names[file].entry(name.text).or_default().push(index);
            }
            let owner = owner.map(|owner| &records[owner]);
            let mut info = build_function(
                function_keys[index],
                function,
                FunctionSource {
                    text: files[file].1,
                    bundled: modules.has_permission(file, ProjectPermission::LangItems),
                    intrinsics,
                },
                &mut models[file],
                implementation_scopes.get(&index).unwrap_or(&types[file]),
                owner,
                &lang_items,
                |name| requirements.lookup(file, name).map(|info| info.key),
            );
            if let Some((_, implementation)) = operation_functions.get(&index) {
                info.public |= implementation.public;
            }
            if let Some(marker) = function.annotations.iter().find(|annotation| {
                modules.has_attribute_role(annotation, super::lang::Role::MostSpecificOverload)
            }) {
                if modules.has_permission(file, ProjectPermission::LangItems) {
                    info.prefers_specific_overload = true;
                } else {
                    models[file].report(
                        Code::Annotation,
                        "only a trusted package can declare this overload preference".into(),
                        marker.name.span.clone(),
                    );
                }
            }
            if derived_paths.contains_key(&index) {
                derive::describe_method(function, &mut info, &mut models[file]);
            }
            if function.phase == ast::CallablePhase::Runtime
                && let Some(marker) = function.annotations.iter().find(|annotation| {
                    modules.has_attribute_role(annotation, super::lang::Role::ComptimeFunction)
                })
            {
                // A method in an impl may be a helper too, such as a target's `check_segment`.
                // `var` parameters are allowed: the evaluator writes them back to the caller.
                if owner.is_none()
                    && function.body.is_some()
                    && info.effect_clause.as_ref().is_none_or(|effects| {
                        !effects.may_suspend() && effects.projections.is_empty()
                    })
                {
                    info.comptime = true;
                } else {
                    models[file].report(
                        Code::CompileTimeHelper,
                        "a compile-time helper needs a body outside an initializer and may only throw".into(),
                        marker.name.span.clone(),
                    );
                }
            }
            info
        })
        .collect();
    let traits = traits::finish(
        trait_definitions,
        trait_impls,
        &declarations,
        &mut functions,
        &mut models,
        &modules,
    );
    let mut families: Vec<_> = names
        .iter()
        .map(|names| build_families(names, &functions, &declarations, &mut models))
        .collect();
    let mut numeric_literals = HashMap::new();
    let mut text_literals = HashMap::<MethodOwner, Vec<BodyKey>>::new();
    let mut bundled_text_literals = HashMap::new();
    // Public bundled literal callables such as `hex` are visible by their bare name, as `md` is.
    let mut public_bundled_literals = Vec::new();
    let mut default_text_literal = None;
    let mut default_char_literal = None;
    let mut default_bytes_literal = None;
    let mut documentation_literal = None;
    let text_input = lang_items.get(&LangItem::TextLiteral);
    let bytes_input = lang_items.get(&LangItem::BytesLiteral);
    for (&(file, declaration, _), function) in declarations.iter().zip(&functions) {
        if declaration.phase != ast::CallablePhase::Literal {
            continue;
        }
        let text_owner = method_owner(function.return_type.as_ref()).filter(|_| {
            matches!(function.parameters.as_slice(), [parameter] if parameter.label.is_none()
                && [text_input, bytes_input]
                    .into_iter()
                    .flatten()
                    .any(|ty| parameter.ty.as_ref() == Some(ty)))
                && declaration.name.as_ref().is_some_and(|name| {
                    literals
                        .get(&(file, name.text))
                        .is_some_and(|keys| keys.contains(&function.body))
                })
        });
        if let Some(owner) = text_owner {
            text_literals.entry(owner).or_default().push(function.body);
            if function.public
                && modules.core_module(file).is_some()
                && function.type_parameters.is_empty()
                && let Some(name) = &declaration.name
            {
                public_bundled_literals.push((name.text, function.body));
            }
        }
        let text_role = match function.role {
            Some(CallableRole::DefaultTextLiteral) => Some((
                &mut default_text_literal,
                text_owner == Some(MethodOwner::Builtin(Primitive::String)),
            )),
            Some(CallableRole::DocumentationLiteral) => Some((
                &mut documentation_literal,
                text_owner.is_some() && matches!(function.return_type, Some(Type::Struct(_))),
            )),
            _ => None,
        };
        if let Some((slot, result_matches)) = text_role {
            if result_matches
                && function.public
                && modules.core_module(file).is_some()
                && function.type_parameters.is_empty()
                && slot.is_none()
                && let Some(name) = &declaration.name
                && let std::collections::hash_map::Entry::Vacant(entry) =
                    bundled_text_literals.entry(name.text)
            {
                entry.insert(function.body);
                *slot = Some(function.body);
            } else {
                models[file].report(
                    Code::LangItem,
                    "the text literal role needs a unique public bundled literal of the declared result type".into(),
                    declaration.name.as_ref().map_or(declaration.span.clone(), |name| name.span.clone()),
                );
            }
        }
        let source_role = match function.role {
            Some(CallableRole::DefaultCharLiteral) => {
                Some((&mut default_char_literal, LangItem::CharLiteral))
            }
            Some(CallableRole::DefaultBytesLiteral) => {
                Some((&mut default_bytes_literal, LangItem::BytesLiteral))
            }
            _ => None,
        };
        if let Some((slot, input)) = source_role {
            let input = lang_items.get(&input);
            if function.public
                && modules.core_module(file).is_some()
                && function.type_parameters.is_empty()
                && function.return_type.is_some()
                && slot.is_none()
                && matches!(function.parameters.as_slice(), [parameter] if parameter.label.is_none()
                    && input.is_some_and(|ty| parameter.ty.as_ref() == Some(ty)))
            {
                *slot = Some(function.body);
            } else {
                models[file].report(
                    Code::LangItem,
                    "a default char or bytes literal role needs a unique public bundled literal taking its source type".into(),
                    declaration.name.as_ref().map_or(declaration.span.clone(), |name| name.span.clone()),
                );
            }
            continue;
        }
        if function.role != Some(CallableRole::NumericLiteral) {
            continue;
        }
        if let Some(Type::Builtin(primitive)) = function.return_type
            && function.public
            && modules.core_module(file).is_some()
            && let [parameter] = function.parameters.as_slice()
            && [LangItem::IntegerLiteral, LangItem::NumberLiteral]
                .iter()
                .any(|role| {
                    lang_items
                        .get(role)
                        .is_some_and(|ty| parameter.ty.as_ref() == Some(ty))
                })
            && let std::collections::hash_map::Entry::Vacant(entry) =
                numeric_literals.entry(primitive)
        {
            entry.insert(function.body);
        } else {
            models[file].report(
                Code::LangItem,
                "each numeric primitive can have one public literal callable".into(),
                declaration
                    .name
                    .as_ref()
                    .map_or(declaration.span.clone(), |name| name.span.clone()),
            );
        }
    }
    for (name, body) in public_bundled_literals {
        bundled_text_literals.entry(name).or_insert(body);
    }
    let attribute_imports = super::imports::resolve_imports(
        &modules,
        files,
        &functions,
        &mut families,
        &mut names,
        &mut models,
        &mut operations,
    );
    let prelude_members = super::imports::install_prelude(
        &modules,
        &names,
        &functions,
        &mut families,
        &mut operations,
        &mut models,
    );
    super::prelude::check(files, &modules, &prelude_members, &mut models);
    let mut subjects = HashMap::new();
    for (file, (ast, _)) in files.iter().enumerate() {
        for (ordinal, implementation) in ast.impls.iter().enumerate() {
            if operation_impls.contains(&(file, ordinal))
                && let Some(operation) =
                    operations.subject(file, implementation, &modules, &mut models[file])
            {
                subjects.insert((file, ordinal), operation);
            }
        }
    }
    let mut shapes = HashSet::new();
    for (index, &(file, function, _)) in declarations.iter().enumerate() {
        let model = &mut models[file];
        let trusted = modules.has_permission(file, ProjectPermission::Intrinsics);
        let mut allowed = Vec::new();
        if function.body.is_none() && trusted {
            allowed.extend_from_slice(core::INTRINSIC_ATTRIBUTES);
        }
        if (function.body.is_none() || function.phase == ast::CallablePhase::Literal)
            && modules.has_permission(file, ProjectPermission::LangItems)
        {
            allowed.push(super::lang::ATTRIBUTE);
        }
        core::check_annotations(&function.annotations, &allowed, model);
        if function.body.is_none() && !trusted {
            for declaration in &functions[index].contracts {
                model.report(
                    Code::ContractUnverified,
                    "a callable needs a body to verify this contract".into(),
                    function.annotations[declaration.annotation]
                        .name
                        .span
                        .clone(),
                );
            }
        }
        if let Some(&(ordinal, implementation)) = operation_functions.get(&index)
            && let Some(&operation) = subjects.get(&(file, ordinal))
            && operations.register(
                file,
                operation,
                (implementation, function),
                (index, &functions[index]),
                &modules,
                model,
            )
            && !shapes.insert((file, operation, call_shape(&functions[index])))
        {
            operations.remove(operation, index);
            model.report(
                Code::DuplicateDeclaration,
                "this provider already declares the same operation signature".into(),
                function
                    .name
                    .as_ref()
                    .map_or_else(|| function.span.clone(), |name| name.span.clone()),
            );
        }
        if function.body.is_none()
            && !traits.is_method_signature(functions[index].body)
            && core::bodyless_kind(function, trusted, modules.host_module(file)).is_none()
        {
            model.report(
                Code::InvalidIntrinsic,
                "a bodyless callable needs an authorized compiler hook or a host implementation"
                    .into(),
                function.span.clone(),
            );
        }
    }
    operations.activate(&modules, &mut models);
    let memberwise = derive::memberwise_template(
        &functions,
        &declarations,
        lang_items.get(&LangItem::ReflectedField),
        &mut models,
    )
    .cloned();
    for record in &mut records {
        record.builder = functions.len();
        functions.push(derive::memberwise(
            memberwise.as_ref(),
            record,
            &types[record.file],
            &mut models[record.file],
            files[record.file].1,
        ));
    }
    for (file, types) in types.iter().enumerate() {
        for (name, ty) in types.iter() {
            if name.contains("::") {
                continue;
            }
            let Type::Struct(shape) = ty else {
                continue;
            };
            let owner = shape.key;
            let record = &records[record_positions[&owner]];
            let constructors: Vec<_> = if record.declaration.initializers.is_empty() {
                memberwise
                    .as_ref()
                    .map(|_| record.builder)
                    .into_iter()
                    .collect()
            } else {
                families[record.file]
                    .get(name.as_str())
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|&index| {
                        functions[index].owner == Some(owner)
                            && (record.file == file || functions[index].public)
                    })
                    .collect()
            };
            let Some(name) = record.declaration.name.as_ref().map(|item| item.text) else {
                continue;
            };
            let family = families[file].entry(name).or_default();
            family.extend(
                constructors
                    .into_iter()
                    .filter(|&index| record.file != file || index == record.builder),
            );
        }
    }
    let fields: Arc<HashMap<_, _>> = records
        .iter()
        .map(|record| {
            let fields = functions[record.builder]
                .parameters
                .iter()
                .zip(&record.declaration.fields)
                .filter_map(|(parameter, field)| {
                    let name = parameter.label?;
                    let ty = parameter.ty.as_ref()?;
                    let keyword = if field.mutable { "var" } else { "let" };
                    Some(FieldSymbol {
                        name,
                        signature: format!("{keyword} {name}: {ty}"),
                    })
                })
                .collect::<Vec<_>>();
            (record.key, fields)
        })
        .collect::<HashMap<_, _>>()
        .into();
    let mut methods_by_type = HashMap::<ItemKey, Vec<FieldSymbol>>::new();
    let mut inherent_named = HashMap::<(MethodOwner, Name), Vec<usize>>::new();
    for (&index, &owner) in &inherent_functions {
        let function = declarations[index].1;
        let Some(name) = function.name.as_ref() else {
            continue;
        };
        inherent_named
            .entry((owner, name.text))
            .or_default()
            .push(index);
        if let MethodOwner::Item(owner) = owner {
            methods_by_type.entry(owner).or_default().push(FieldSymbol {
                name: name.text,
                signature: callable_signature(name.text.as_str(), &functions[index], None).label,
            });
        }
    }
    let methods: Arc<HashMap<_, _>> = methods_by_type.into();
    let callable_positions: HashMap<_, _> = functions
        .iter()
        .enumerate()
        .map(|(index, function)| (function.body, index))
        .collect();
    for (file, model) in models.iter_mut().enumerate() {
        model.visible_callables = families[file]
            .values()
            .flatten()
            .filter_map(|&index| {
                let (file, function, _) = *declarations.get(index)?;
                Some((file, function.name.as_ref()?.span.start))
            })
            .collect();
        for name in operations.visible_names(file) {
            let Some(candidates) = operations.candidates(file, name.as_str(), &modules, &functions)
            else {
                continue;
            };
            model.operations.push(name);
            model
                .visible_callables
                .extend(candidates.functions.into_iter().filter_map(|key| {
                    let (provider, function, _) = declarations.get(callable_positions[&key])?;
                    Some((*provider, function.name.as_ref()?.span.start))
                }));
        }
        model.operations.sort_unstable();
        model.visible_callables.sort_unstable();
        model.visible_structs = types[file]
            .values()
            .filter_map(|ty| {
                let Type::Struct(shape) = ty else {
                    return None;
                };
                let record = &records[record_positions[&shape.key]];
                Some((record.file, record.declaration.name.as_ref()?.span.start))
            })
            .collect();
        model.visible_structs.sort_unstable();
        model.visible_structs.dedup();
        model.fields = fields.clone();
        model.methods = methods.clone();
        for (&name, indices) in &families[file] {
            if indices.iter().any(|&index| {
                let target = &functions[index];
                is_constructor(target)
                    || target
                        .parameters
                        .iter()
                        .any(|parameter| parameter.has_default)
            }) {
                let signatures = indices
                    .iter()
                    .map(|&index| callable_signature(name.as_str(), &functions[index], None))
                    .collect();
                model
                    .callable_signatures
                    .insert(Name::new(name.as_str()), signatures);
            }
        }
        for (local_name, ty) in types[file].iter() {
            if local_name.contains("::") {
                continue;
            }
            let Type::Enum(enumeration) = ty else {
                continue;
            };
            let Some(enumeration) = enum_positions
                .get(&enumeration.key)
                .and_then(|&index| enumerations.get(index))
            else {
                continue;
            };
            let shape = enumeration.shape();
            model
                .enum_variants
                .entry(enumeration.key)
                .or_insert_with(|| enum_variant_symbols(&shape));
            for variant in shape.variants {
                let Some(variant_name) = variant.name else {
                    continue;
                };
                let records::VariantShapePayload::Named(fields) = variant.payload else {
                    continue;
                };
                if fields.is_empty() {
                    continue;
                }
                let key = Name::new(&format!("{local_name}::{variant_name}"));
                let signature = named_variant_signature(local_name, variant_name.as_str(), &fields);
                model
                    .callable_signatures
                    .entry(key)
                    .or_default()
                    .push(signature);
            }
        }
    }
    let mut function_files: Vec<_> = declarations.iter().map(|(file, _, _)| *file).collect();
    function_files.extend(records.iter().map(|record| record.file));
    let mut annotated_functions = vec![Vec::new(); files.len()];
    for (index, &(file, function, _)) in declarations.iter().enumerate() {
        if !function.annotations.is_empty()
            || function
                .parameters
                .iter()
                .any(|parameter| !parameter.annotations.is_empty())
        {
            annotated_functions[file].push(index);
        }
    }
    paths.extend(declarations.iter().enumerate().skip(paths.len()).map(
        |(index, &(file, function, _))| {
            derived_paths
                .get(&index)
                .or_else(|| operation_paths.get(&index))
                .copied()
                .unwrap_or_else(|| {
                    NodePath::find_nested(files[file].0, function)
                        .expect("nested callables come from the AST")
                })
        },
    ));
    let mut derives_by_subject_file = HashMap::<usize, Vec<usize>>::new();
    for &index in derived_paths.keys() {
        if let Some(subject) = inherent_owner(implementation_scopes[&index].get("Self")) {
            derives_by_subject_file
                .entry(subject.file.index())
                .or_default()
                .push(index);
        }
    }
    for methods in derives_by_subject_file.values_mut() {
        methods.sort_unstable();
    }
    let mut scope = PackageScope {
        requirements,
        callable_positions,
        derives_by_subject_file,
        declarations: declarations
            .iter()
            .map(|&(file, function, owner)| (file, Arc::new(function.clone()), owner))
            .collect(),
        paths,
        functions,
        operations,
        modules,
        families,
        names,
        literals,
        resource_callables,
        numeric_literals,
        text_literals,
        bundled_text_literals,
        default_text_literal,
        default_char_literal,
        default_bytes_literal,
        types,
        records,
        record_positions,
        enumerations,
        enum_positions,
        implementation_scopes,
        function_files,
        annotated_functions,
        inherent_named,
        traits,
        lang_items,
        opaque_bounds,
        constants: vec![HashMap::new(); files.len()],
        attributes: Vec::new(),
    };
    for (file, (ast, _)) in files.iter().enumerate() {
        let dummy = empty_function(file);
        let mut ordinals = HashMap::<Name, usize>::new();
        for binding in &ast.constants {
            let body = Body {
                function: &dummy,
                parameters: 0,
                initializer_body: false,
                pure: true,
                unreachable: false,
                loop_frame: None,
                lambda: None,
                defer_depth: 0,
            };
            let resolver = scope.scope(file, None);
            let binding_scope = Scope {
                resolver: &resolver,
                pipe: None,
                refinements: &[],
            };
            let (ty, _) = models[file].binding_type(binding, body, binding_scope);
            if let Some(name) = &binding.name {
                let ordinal = ordinals.entry(name.text).or_default();
                let id = DefKey::Item(ItemKey::new(file, ItemKind::Constant, name.text, *ordinal));
                *ordinal += 1;
                models[file].declare_binding(name, ty.clone(), BindingKind::Const, id);
                if scope.constants[file]
                    .insert(
                        name.text,
                        ModuleConstant {
                            public: binding.public,
                            definition: (id, ty),
                        },
                    )
                    .is_some()
                {
                    models[file].report(
                        Code::DuplicateBinding,
                        format!("constant `{}` is already declared", name.text),
                        name.span.clone(),
                    );
                }
            }
        }
    }

    annotation::index(files, &mut scope, &mut models, &attribute_imports);

    // Collect the types first, so defaults can call functions declared later in the file.
    let scope_for = |file: usize, function| scope.scope(file, Some(function));
    let mut scratch: Vec<_> = files.iter().map(|_| empty_model(core)).collect();
    check_defaults(&declarations, &scope.records, scope_for, &mut scratch);
    check_defaults(&declarations, &scope.records, scope_for, &mut models);
    for (file, model) in models.iter_mut().enumerate() {
        let resolver = scope.scope(file, None);
        let context = Scope {
            resolver: &resolver,
            pipe: None,
            refinements: &[],
        };
        let dummy = empty_function(file);
        for (ty, span, binder) in std::mem::take(&mut model.opaque_type_uses) {
            let caller = binder
                .and_then(|key| {
                    scope
                        .callable_positions
                        .get(&BodyKey::Function(key))
                        .map(|&index| &scope.functions[index])
                        .or_else(|| implementation_bounds.get(&key))
                })
                .unwrap_or(&dummy);
            model.check_opaque_bounds(&ty, span, context, caller);
        }
    }
    (scope, models)
}

/// Where a declared callable sits in its file's AST.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NodePath {
    Function(usize),
    Initializer {
        owner: usize,
        index: usize,
    },
    /// A function of an `impl` whose subject resolved to an operation. `implementation` indexes
    /// the file's `impls`, as for `TraitFunction`.
    OperationFunction {
        implementation: usize,
        index: usize,
    },
    InherentFunction {
        implementation: usize,
        index: usize,
    },
    TraitMethod {
        declaration: usize,
        index: usize,
    },
    TraitFunction {
        implementation: usize,
        index: usize,
    },
    Derived {
        implementation: usize,
        template_file: usize,
        template_impl: usize,
        index: usize,
    },
}

impl NodePath {
    fn find_nested(ast: &SourceFile, function: &Function) -> Option<Self> {
        let same = |candidate: &Function| std::ptr::eq(candidate, function);
        for (owner, declaration) in ast.structs.iter().enumerate() {
            if let Some(index) = declaration.initializers.iter().position(same) {
                return Some(Self::Initializer { owner, index });
            }
        }
        for (implementation, inherent) in ast.inherent_impls.iter().enumerate() {
            if let Some(index) = inherent.functions.iter().position(same) {
                return Some(Self::InherentFunction {
                    implementation,
                    index,
                });
            }
        }
        for (declaration, trait_) in ast.traits.iter().enumerate() {
            if let Some(index) = trait_.methods.iter().position(same) {
                return Some(Self::TraitMethod { declaration, index });
            }
        }
        for (implementation, declaration) in ast.impls.iter().enumerate() {
            if let Some(index) = declaration.functions.iter().position(same) {
                return Some(Self::TraitFunction {
                    implementation,
                    index,
                });
            }
        }
        None
    }

    pub(crate) fn item_function(self, item: &ast::Item) -> Option<&Function> {
        match (self, item) {
            (Self::Function(_), ast::Item::Function(function)) => Some(function),
            (Self::Initializer { index, .. }, ast::Item::Struct(item)) => {
                item.initializers.get(index)
            }
            (Self::InherentFunction { index, .. }, ast::Item::InherentImpl(item)) => {
                item.functions.get(index)
            }
            (Self::TraitMethod { index, .. }, ast::Item::Trait(item)) => item.methods.get(index),
            (
                Self::TraitFunction { index, .. } | Self::OperationFunction { index, .. },
                ast::Item::Impl(item),
            ) => item.functions.get(index),
            _ => None,
        }
    }
}

/// A declared callable: its file, its syntax and the struct it initializes, if any.
pub(super) type Declared = (usize, Arc<Function>, Option<usize>);

/// Everything about a package that function bodies resolve against: declarations, signatures,
/// imports, operations and constants. It is computed before any body and does not depend on
/// bodies, so it can be cached while bodies change.
pub(crate) struct PackageScope {
    callable_positions: HashMap<BodyKey, usize>,
    derives_by_subject_file: HashMap<usize, Vec<usize>>,
    pub(super) declarations: Vec<Declared>,
    /// The AST location of each declared callable, parallel to `declarations`.
    pub(crate) paths: Vec<NodePath>,
    pub(super) functions: Vec<FunctionInfo>,
    operations: Operations,
    requirements: super::requirements::Requirements,
    modules: Modules,
    pub(super) families: Vec<Families>,
    names: Vec<Families>,
    literals: HashMap<(usize, Name), Vec<BodyKey>>,
    resource_callables: HashMap<(usize, Name), Vec<BodyKey>>,
    numeric_literals: HashMap<Primitive, BodyKey>,
    text_literals: HashMap<MethodOwner, Vec<BodyKey>>,
    bundled_text_literals: HashMap<Name, BodyKey>,
    default_text_literal: Option<BodyKey>,
    default_char_literal: Option<BodyKey>,
    default_bytes_literal: Option<BodyKey>,
    pub(super) types: Vec<TypeScope>,
    pub(super) records: Vec<Record>,
    record_positions: HashMap<ItemKey, usize>,
    pub(super) enumerations: Vec<records::Enumeration>,
    enum_positions: HashMap<ItemKey, usize>,
    implementation_scopes: HashMap<usize, TypeScope>,
    function_files: Vec<usize>,
    annotated_functions: Vec<Vec<usize>>,
    inherent_named: HashMap<(MethodOwner, Name), Vec<usize>>,
    traits: traits::Traits,
    lang_items: HashMap<LangItem, Type>,
    opaque_bounds: HashMap<ItemKey, traits::Bounds>,
    pub(super) constants: Vec<HashMap<Name, ModuleConstant>>,
    attributes: Vec<annotation::VisibleAttributes>,
}

#[derive(Clone)]
pub(super) struct ModuleConstant {
    public: bool,
    pub(super) definition: (DefKey, Option<Type>),
}

impl PackageScope {
    pub(crate) fn compile_time_callable(&self, caller: usize, function: &FunctionInfo) -> bool {
        if function.has_compile_time_body() {
            return true;
        }
        if function.phase != ast::CallablePhase::Runtime
            || function.const_intrinsic.is_some()
            || function
                .effect_clause
                .as_ref()
                .is_some_and(|effects| effects.may_suspend())
        {
            return false;
        }
        let Some(index) = self.callable_position(function.body) else {
            return false;
        };
        let target = self.declaration_file(index);
        let modules = &self.modules;
        !modules.host_module(target)
            && (target == caller
                || modules.packages[caller]
                    .as_ref()
                    .zip(modules.packages[target].as_ref())
                    .is_some_and(|(caller, callee)| caller == callee))
    }

    pub(crate) fn loader_imports(&self) -> &[(usize, Expr)] {
        &self.modules.loaders
    }

    pub(crate) fn compile_loader_call(
        &self,
        core: &Arc<CoreTypes>,
        file: usize,
        expression: &Expr,
    ) -> (Result<crate::eval::Expression, Diagnostic>, SemanticModel) {
        let resolver = PackageResolver {
            compiling: true,
            ..self.scope(file, None)
        };
        evaluation::compile_loader_call(core, file, expression, &resolver)
    }

    pub(crate) fn compile_bootstrap_callable(
        &self,
        core: &Arc<CoreTypes>,
        key: BodyKey,
        declaration: &Function,
    ) -> Option<Arc<crate::eval::Program>> {
        let index = self.callable_position(key)?;
        let info = self.callable(index)?;
        let file = self.declaration_file(index);
        if !info.has_compile_time_body()
            && (self.modules.host_module(file)
                || !matches!(
                    info.phase,
                    ast::CallablePhase::Runtime | ast::CallablePhase::Literal
                ))
        {
            return None;
        }
        let resolver = PackageResolver {
            compiling: matches!(
                info.phase,
                ast::CallablePhase::Loader | ast::CallablePhase::Searcher
            ),
            defer_attributes: true,
            ..self.scope(file, Some(index))
        };
        evaluation::compile_program(
            core,
            evaluation::ProgramBody::Block(declaration.body.as_ref()?),
            &declaration.parameters,
            info,
            &resolver,
            evaluation::diagnostic,
        )
        .program
    }
    pub(crate) fn compile_family(
        &self,
        file: usize,
        module: Option<Name>,
        name: Name,
    ) -> Option<Vec<BodyKey>> {
        let owner = match module {
            Some(module) => self.modules.resolve(file, module.as_str())?,
            None => file,
        };
        let keys = self.resource_callables.get(&(owner, name))?;
        let visible: Vec<_> = keys
            .iter()
            .copied()
            .filter(|key| owner == file || self.functions[self.callable_positions[key]].public)
            .collect();
        (!visible.is_empty()).then_some(visible)
    }
    pub(crate) fn default_text_literal(&self) -> Option<BodyKey> {
        self.default_text_literal
    }

    pub(crate) fn default_char_literal(&self) -> Option<BodyKey> {
        self.default_char_literal
    }

    pub(crate) fn default_bytes_literal(&self) -> Option<BodyKey> {
        self.default_bytes_literal
    }

    pub(crate) fn prefixed_text_literals(&self, file: usize, owner: MethodOwner) -> Vec<BodyKey> {
        if owner == MethodOwner::Builtin(Primitive::String) {
            return self.default_text_literal.into_iter().collect();
        }
        let Some(keys) = self.text_literals.get(&owner) else {
            return Vec::new();
        };
        let from_file = |candidate| {
            keys.iter().copied().filter(move |key| {
                let index = self.callable_positions[key];
                self.function_files[index] == candidate
                    && (file == candidate || self.functions[index].public)
            })
        };
        if let MethodOwner::Item(item) = owner {
            let owned: Vec<_> = from_file(item.file.index()).collect();
            if !owned.is_empty() {
                return owned;
            }
        }
        from_file(file).collect()
    }
    pub(crate) fn numeric_literal(&self, primitive: Primitive) -> Option<BodyKey> {
        self.numeric_literals.get(&primitive).copied()
    }
    pub(crate) fn index_attachments(
        &self,
        ast: &SourceFile,
        file: usize,
        base: &SemanticModel,
    ) -> AttributeIndex {
        annotation::index_attachments(ast, self, file, base)
    }

    pub(crate) fn check_attached_attributes(
        &self,
        file: usize,
        base: &SemanticModel,
        owner: DefKey,
        sites: &[Attachment],
        filter: Option<&Type>,
        evaluate: &crate::eval::Evaluate<'_>,
    ) -> SemanticModel {
        annotation::check_attached(self, file, base, owner, sites, filter, evaluate)
    }
    pub(crate) fn literal_targets(&self, file: usize, target: Name) -> Vec<BodyKey> {
        let path = normalize(target.as_str());
        let (owner, name) = match path.rsplit_once("::") {
            Some((module, name)) => {
                let Some(owner) = self.modules.resolve(file, module) else {
                    return Vec::new();
                };
                (owner, Name::new(name))
            }
            None => (file, target),
        };
        let local: Vec<_> = self
            .literals
            .get(&(owner, name))
            .into_iter()
            .flatten()
            .copied()
            .filter(|key| owner == file || self.functions[self.callable_positions[key]].public)
            .collect();
        if local.is_empty() && !path.contains("::") {
            self.bundled_text_literals
                .get(&name)
                .copied()
                .into_iter()
                .collect()
        } else {
            local
        }
    }
    pub(crate) fn contract_schema(&self, file: usize) -> &contracts::Schema {
        self.types[file].contract_schema()
    }

    pub(super) fn scope_schema(&self) -> &super::scope::ScopeSchema {
        &self.modules.scope_schema
    }

    pub(crate) fn attribute_family(
        &self,
        file: usize,
        name: Name,
    ) -> &[Arc<AttributeDeclarationInfo>] {
        self.attributes
            .get(file)
            .and_then(|scope| scope.get(&name))
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn attribute_names(&self, file: usize) -> Vec<Name> {
        let Some(scope) = self.attributes.get(file) else {
            return Vec::new();
        };
        let mut names: Vec<_> = scope.keys().copied().collect();
        names.sort_unstable();
        names
    }

    pub(crate) fn allows_compiler_attributes(
        &self,
        file: usize,
        permission: ProjectPermission,
    ) -> bool {
        self.modules.has_permission(file, permission)
    }

    /// The `compiler::lang` role of the bundled attribute `name` names, as written.
    pub(crate) fn attribute_name_role(&self, name: &str) -> Option<super::lang::Role> {
        self.modules.attribute_role(name)
    }

    pub(crate) fn module_reference(&self, file: usize, path: Name) -> Option<FileId> {
        self.modules.resolve(file, path.as_str()).map(FileId::new)
    }

    pub(crate) fn reference_module_name(&self, file: usize, module: FileId) -> Option<Name> {
        if file == module.index() {
            return Some(Name::new("self"));
        }
        self.modules
            .names
            .get(module.index())?
            .as_deref()
            .map(Name::new)
    }

    pub(crate) fn public_constant_reference(&self, file: usize, name: Name) -> Option<DefKey> {
        let path = normalize(name.as_str());
        let (owner, member) = match path.rsplit_once("::") {
            Some((module, member)) => (self.modules.resolve(file, module)?, member),
            None => (file, path.as_str()),
        };
        let constant = self.constants[owner].get(member)?;
        constant.public.then_some(constant.definition.0)
    }

    pub(crate) fn operation_role_name(&self, role: OperationRole) -> Option<Name> {
        self.operations.role_name(role, &self.modules)
    }

    pub(crate) fn lang_type(&self, role: LangItem) -> Option<&Type> {
        self.lang_items.get(&role)
    }

    pub(crate) fn scope(&self, file: usize, callable: Option<usize>) -> PackageResolver<'_> {
        PackageResolver {
            package: self,
            file,
            callable,
            attribute_owner: None,
            evaluator: None,
            defer_attributes: false,
            compiling: false,
        }
    }

    fn attribute_scope<'a>(
        &'a self,
        key: ItemKey,
        evaluator: Option<&'a crate::eval::Evaluate<'a>>,
    ) -> Option<PackageResolver<'a>> {
        let file = key.file.index();
        let definition = self
            .attribute_family(file, key.name)
            .iter()
            .find(|entry| entry.key == key)?;
        Some(PackageResolver {
            attribute_owner: Some(&definition.callable),
            defer_attributes: evaluator.is_none(),
            evaluator,
            ..self.scope(file, None)
        })
    }

    pub(crate) fn attribute_role(&self, key: ItemKey) -> Option<super::lang::Role> {
        self.attribute_family(key.file.index(), key.name)
            .iter()
            .find(|entry| entry.key == key)?
            .role
    }

    pub(crate) fn compile_attribute_body(
        &self,
        key: ItemKey,
        declaration: &ast::AttributeDeclaration,
        core: &Arc<CoreTypes>,
    ) -> Option<AttributeCompilation> {
        let resolver = self.attribute_scope(key, None)?;
        Some(evaluation::compile_attribute_body(
            core,
            key,
            declaration,
            resolver.attribute_owner?,
            &resolver,
        ))
    }

    pub(crate) fn compile_constant(
        &self,
        key: ItemKey,
        binding: &Binding,
        core: &Arc<CoreTypes>,
    ) -> Option<Arc<crate::eval::Program>> {
        let file = key.file.index();
        let expected = self
            .constants
            .get(file)?
            .get(&key.name)?
            .definition
            .1
            .as_ref();
        evaluation::compile_constant(
            core,
            file,
            binding.value.as_ref()?,
            expected,
            &self.scope(file, None),
        )
    }

    pub(crate) fn check_attribute_body_annotations(
        &self,
        key: ItemKey,
        model: &SemanticModel,
        evaluator: &crate::eval::Evaluate<'_>,
    ) -> Option<SemanticModel> {
        let resolver = self.attribute_scope(key, Some(evaluator))?;
        Some(resolve_deferred_attributes(
            model,
            key.file.index(),
            &resolver,
            BodyKey::Item(key),
        ))
    }

    /// Operation implementations in resolver order, preserving provider visibility rules.
    pub(crate) fn operation_overloads(
        &self,
        file: usize,
        name: Name,
        keys: &super::ScopeKeys,
    ) -> Option<Vec<super::CallableKey>> {
        let candidates = self.scope(file, None).operation(name.as_str())?;
        Some(
            candidates
                .functions
                .iter()
                .map(|key| keys.callables[self.callable_positions[key]].clone())
                .collect(),
        )
    }

    /// The number of declared callables, which is the range of body indices.
    pub(crate) fn declaration_count(&self) -> usize {
        self.declarations.len()
    }

    pub(crate) fn derives_for_subject_file(&self, file: usize) -> &[usize] {
        self.derives_by_subject_file
            .get(&file)
            .map_or(&[], Vec::as_slice)
    }

    /// The file that declares callable `index`.
    pub(crate) fn declaration_file(&self, index: usize) -> usize {
        self.declarations[index].0
    }

    pub(crate) fn callable(&self, index: usize) -> Option<&FunctionInfo> {
        self.functions.get(index)
    }

    pub(crate) fn callable_position(&self, key: BodyKey) -> Option<usize> {
        self.callable_positions.get(&key).copied()
    }

    pub(crate) fn body_key(&self, index: usize) -> BodyKey {
        self.functions[index].body
    }

    pub(crate) fn record_by_key(&self, key: ItemKey) -> Option<&Record> {
        self.records.get(*self.record_positions.get(&key)?)
    }

    pub(crate) fn field_visible(&self, key: ItemKey, index: usize, file: usize) -> bool {
        self.record_by_key(key).is_some_and(|record| {
            record.file == file || record.public_fields.get(index).copied().unwrap_or(false)
        })
    }

    pub(crate) fn declared_fields(&self, key: ItemKey) -> Option<Vec<(Name, Type)>> {
        let record = self.record_by_key(key)?;
        self.functions[record.builder]
            .parameters
            .iter()
            .map(|parameter| Some((parameter.label?, parameter.ty.clone()?)))
            .collect()
    }

    pub(crate) fn enumeration_by_key(&self, key: ItemKey) -> Option<&records::Enumeration> {
        self.enumerations.get(*self.enum_positions.get(&key)?)
    }

    pub(crate) fn opaque_bounds(&self, key: ItemKey) -> Option<&traits::Bounds> {
        self.opaque_bounds.get(&key)
    }

    pub(crate) fn declaring_trait(&self, method: BodyKey) -> Option<Arc<TraitType>> {
        self.traits.declaring_trait(method)
    }

    pub(crate) fn enum_shape(&self, key: ItemKey) -> Option<records::EnumShape> {
        self.enumeration_by_key(key)
            .map(records::Enumeration::shape)
    }

    pub(crate) fn inherent_methods(
        &self,
        file: usize,
        owner: MethodOwner,
        name: Name,
    ) -> Vec<BodyKey> {
        self.inherent_named
            .get(&(owner, name))
            .into_iter()
            .flatten()
            .copied()
            .filter(|&index| self.function_files[index] == file || self.functions[index].public)
            .map(|index| self.body_key(index))
            .collect()
    }

    pub(crate) fn inherent_indices(&self, owner: ItemKey) -> impl Iterator<Item = usize> + '_ {
        self.inherent_named
            .iter()
            .filter(move |((key, _), _)| *key == MethodOwner::Item(owner))
            .flat_map(|(_, indices)| indices.iter().copied())
    }

    /// Preserve the default expressions' local identities within this callable.
    pub(crate) fn body_locals(&self, index: usize, base: &SemanticModel) -> Vec<Local> {
        let owner = self.functions[index].body;
        base.locals
            .iter()
            .filter(
                |local| matches!(local.key, DefKey::Local { owner: other, .. } if other == owner),
            )
            .cloned()
            .collect()
    }

    /// Report effects with what each callable throws, then order each file's diagnostics by
    /// position.
    /// Label one file's signatures, calls and `throws` hints with what each callable throws.
    pub(crate) fn label_effects(
        &self,
        file: usize,
        model: &mut SemanticModel,
        escaping: &dyn Fn(BodyKey) -> EffectSet,
    ) {
        super::effects::label(
            &self.functions,
            &self.declarations,
            &self.callable_positions,
            file,
            model,
            escaping,
        );
    }

    pub(crate) fn label_contracts(&self, file: usize, model: &mut SemanticModel) {
        use super::{attribute_render, constant::ConstValue};
        use std::fmt::Write as _;

        let Some((type_test, negation)) = self.contract_schema(file).predicates() else {
            return;
        };
        let mut applications = HashMap::<DefKey, Vec<_>>::new();
        for (owner, value) in &model.attribute_values {
            let DefKey::Function(key) = *owner else {
                continue;
            };
            let Some(index) = self.callable_position(BodyKey::Function(key)) else {
                continue;
            };
            let function = &self.functions[index];
            if let Some(contract) = function
                .contracts
                .iter()
                .find(|contract| contract.span == value.span)
            {
                applications
                    .entry(*owner)
                    .or_default()
                    .push((contract, function, value));
            }
        }
        if applications.is_empty() {
            return;
        }
        for declaration in &mut model.declarations {
            let Some(mut values) = applications.remove(&declaration.id) else {
                continue;
            };
            values.sort_by_cached_key(|(contract, _, _)| contract.contract.order_key());
            let mut prefix = String::new();
            for (_, function, value) in values {
                let ConstValue::Record { fields, .. } = &value.value else {
                    continue;
                };
                let Some(attribute) = self
                    .attribute_family(value.attribute.file.index(), value.attribute.name)
                    .iter()
                    .find(|attribute| attribute.key == value.attribute)
                else {
                    continue;
                };
                let Some(namespace) = self.modules.names[value.attribute.file.index()]
                    .as_deref()
                    .and_then(|path| path.strip_prefix("nv::lang::"))
                else {
                    continue;
                };
                let name = format!("{namespace}::{}", value.attribute.name);
                let binding = |parameter| {
                    let DefKey::Parameter { index, .. } = parameter else {
                        return None;
                    };
                    function
                        .parameters
                        .get(index)?
                        .binding
                        .as_ref()
                        .map(|binding| binding.text)
                };
                let printer = attribute_render::Printer {
                    binding: &binding,
                    type_test,
                    negation,
                };
                let Some(arguments) = fields
                    .iter()
                    .zip(&attribute.callable.parameters)
                    .map(|((_, value), parameter)| Some((parameter.label, printer.value(value)?)))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                attribute_render::write_application(&mut prefix, &name, arguments)
                    .expect("writing to String");
            }
            if !prefix.is_empty() {
                prefix
                    .write_str(&declaration.signature)
                    .expect("writing to String");
                declaration.signature = prefix.into();
            }
        }
    }

    /// The callables each initializer delegates to, from the effects of `models`: every file's
    /// model before bodies and every body.
    pub(crate) fn delegations<'a>(
        &self,
        models: impl IntoIterator<Item = &'a SemanticModel>,
    ) -> super::Delegations {
        super::effects::delegations(models)
    }

    /// One file's semantic diagnostics: those of its model before bodies, then those of its
    /// `bodies` in declaration order, then initializer cycles and escaping errors of their
    /// effects, ordered by position. `escaping` gives what a callable throws.
    pub(crate) fn file_diagnostics(
        &self,
        scoped: &SemanticModel,
        bodies: &[&super::ProjectedBodyForDiagnostics],
        delegations: &super::Delegations,
        escaping: &dyn Fn(BodyKey) -> EffectSet,
    ) -> Vec<crate::Diagnostic> {
        let mut diagnostics = scoped.diagnostics.clone();
        for body in bodies {
            diagnostics.extend(body.diagnostics.iter().cloned());
        }
        let effects = scoped
            .effects
            .iter()
            .chain(bodies.iter().flat_map(|body| &body.effects));
        super::effects::check(
            &self.functions,
            &self.callable_positions,
            effects,
            delegations,
            escaping,
            &mut diagnostics,
        );
        diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
        diagnostics
    }

    /// The explicit `throws` clause, including an empty set when it names `Never`.
    pub(crate) fn effect_ceiling(&self, index: usize) -> Option<EffectSet> {
        let function = self.functions.get(index)?;
        function.effect_clause.clone()
    }

    pub(crate) fn throws_ceiling(&self, index: usize) -> Option<EffectSet> {
        let function = self.functions.get(index)?;
        function.error_type.as_ref()?;
        Some(super::effects::declared(function))
    }

    /// The explicit `requires` clause identities, when written.
    pub(crate) fn requires_ceiling(&self, index: usize) -> Option<&[super::def_key::ItemKey]> {
        self.functions.get(index)?.requires_clause.as_deref()
    }

    /// The declared value type of requirement `key`, when this package owns it.
    pub(crate) fn requirement_type(&self, key: super::def_key::ItemKey) -> Option<&Type> {
        self.requirements.get(key).map(|info| &info.ty)
    }

    /// Compare a callable's written `requires` clause with what its body and callees need.
    pub(crate) fn requirement_contract_diagnostics(
        &self,
        index: usize,
        inferred: &[super::def_key::ItemKey],
    ) -> Vec<crate::Diagnostic> {
        let Some(ceiling) = self.requires_ceiling(index) else {
            return Vec::new();
        };
        let Some((_, declaration, _)) = self.declarations.get(index) else {
            return Vec::new();
        };
        let span = declaration
            .name
            .as_ref()
            .map(|name| name.span.clone())
            .or_else(|| declaration.body.as_ref().map(|body| body.span.clone()))
            .unwrap_or(0..0);
        let mut diagnostics = Vec::new();
        for requirement in inferred.iter().filter(|key| !ceiling.contains(key)) {
            diagnostics.push(Code::RequirementNotInContract.diagnostic(
                format!(
                    "this function requires `{}`, which the written `requires` clause does not cover",
                    requirement.name
                ),
                span.clone(),
            ));
        }
        for requirement in ceiling.iter().filter(|key| !inferred.contains(key)) {
            diagnostics.push(Code::RequirementUnusedInContract.diagnostic(
                format!(
                    "`requires` names `{}`, but the body never needs it",
                    requirement.name
                ),
                span.clone(),
            ));
        }
        diagnostics
    }

    pub(crate) fn callable_parameters(&self, index: usize) -> Option<&[ast::Parameter]> {
        self.declarations
            .get(index)
            .map(|(_, function, _)| function.parameters.as_slice())
    }

    /// The compiler hook of a bodyless intrinsic declaration.
    pub(crate) fn intrinsic_hook(&self, index: usize) -> Option<&str> {
        let (file, function, _) = self.declarations.get(index)?;
        let permitted = self
            .modules
            .has_permission(*file, ProjectPermission::Intrinsics);
        if function.body.is_none()
            && core::bodyless_kind(function, permitted, self.modules.host_module(*file))
                == Some(core::BodylessKind::Intrinsic)
        {
            core::annotation(&function.annotations, "compiler::intrinsic")
        } else {
            None
        }
    }

    /// Whether callable `index` is implemented by the host: declared without a body in a module
    /// of a host package.
    pub(crate) fn is_host_callable(&self, index: usize) -> bool {
        self.declarations
            .get(index)
            .is_some_and(|(file, function, _)| {
                function.body.is_none()
                    && self.modules.host_module(*file)
                    && core::bodyless_kind(
                        function,
                        self.modules
                            .has_permission(*file, ProjectPermission::Intrinsics),
                        true,
                    ) != Some(core::BodylessKind::Intrinsic)
                    && !self.traits.is_method_signature(self.functions[index].body)
            })
    }

    /// The function syntax of declared callable `index`, when it is a host-package operation.
    pub(crate) fn host_callable_function(&self, index: usize) -> Option<&Function> {
        self.is_host_callable(index)
            .then(|| {
                self.declarations
                    .get(index)
                    .map(|(_, function, _)| function.as_ref())
            })
            .flatten()
    }

    /// The callables that code owned by `owner` names, called or used as values, as recorded
    /// in `models`. The owner identifies a body and its parameter defaults.
    pub(crate) fn uses(&self, owner: BodyKey, models: &[&SemanticModel]) -> Vec<BodyKey> {
        models
            .iter()
            .flat_map(|model| &model.function_uses)
            .filter(|(user, _)| *user == owner)
            .map(|&(_, target)| target)
            .collect()
    }

    /// The file that holds the calls of callable `index`, or `None` for struct builders.
    pub(crate) fn callable_file(&self, index: usize) -> Option<usize> {
        self.declarations.get(index).map(|(file, _, _)| *file)
    }

    /// The function type of declared callable `index`, throwing `effects`. Unknown parameter
    /// and return types are holes.
    pub(super) fn function_type(&self, index: usize, effects: EffectSet) -> Type {
        let function = &self.functions[index];
        Type::function(
            function
                .parameters
                .iter()
                .map(|parameter| FunctionParam {
                    mutable: parameter.mutable,
                    label: parameter.label,
                    binding: parameter.binding.as_ref().map(|binding| binding.text),
                    ty: parameter.ty.clone().unwrap_or(Type::Hole),
                    has_default: false,
                })
                .collect(),
            function.return_type.clone().unwrap_or(Type::Hole),
            effects,
        )
    }

    /// The errors callable `index` declares with `throws`, if any.
    pub(super) fn declared_effects(&self, index: usize) -> EffectSet {
        super::effects::declared(&self.functions[index])
    }
}

fn build_families(
    by_name: &HashMap<Name, Vec<usize>>,
    functions: &[FunctionInfo],
    declarations: &[(usize, &Function, Option<usize>)],
    models: &mut [SemanticModel],
) -> Families {
    let mut families = Families::new();
    for (name, indices) in by_name {
        let mut shapes = HashSet::new();
        let mut members = Vec::new();
        for &index in indices {
            let target = &functions[index];
            if shapes.insert((target.owner, call_shape(target))) {
                members.push(index);
                continue;
            }
            let (file, function, _) = declarations[index];
            if let Some(declared_name) = &function.name {
                let subject = if target.owner.is_some() {
                    format!("initializer for `{name}`")
                } else {
                    format!("function `{name}`")
                };
                models[file]
                    .diagnostics
                    .push(Code::DuplicateDeclaration.diagnostic(
                        format!("{subject} has the same call signature as a previous declaration"),
                        declared_name.span.clone(),
                    ));
            }
        }
        families.insert(*name, members);
    }
    families
}

fn call_shape(function: &FunctionInfo) -> CallShape {
    let parameters = function
        .parameters
        .iter()
        .map(|parameter| {
            let ty = parameter.ty.as_ref().map(shape_type);
            (parameter.label, parameter.mutable, ty)
        })
        .collect();
    (function.type_parameters.len(), parameters)
}

pub(super) fn shape_type(ty: &Type) -> ShapeType {
    match ty {
        Type::Builtin(primitive) => ShapeType::Builtin(*primitive),
        Type::Hole => unreachable!(),
        Type::Struct(shape) => {
            ShapeType::Struct(shape.key, shape.arguments.iter().map(shape_type).collect())
        }
        Type::Enum(enumeration) => ShapeType::Enum(
            enumeration.key,
            enumeration.arguments.iter().map(shape_type).collect(),
        ),
        Type::Parameter { index, .. } => ShapeType::Parameter(*index),
        Type::Applied(primitive, arguments) => {
            ShapeType::Applied(*primitive, arguments.iter().map(shape_type).collect())
        }
        Type::Function(function) => ShapeType::Function(
            function
                .parameters
                .iter()
                .map(|parameter| (parameter.mutable, shape_type(&parameter.ty)))
                .collect(),
            Box::new(shape_type(&function.return_type)),
        ),
        Type::Union(members) => ShapeType::Union(members.iter().map(shape_type).collect()),
        Type::Opaque(shape) => {
            ShapeType::Opaque(shape.key, shape.arguments.iter().map(shape_type).collect())
        }
        Type::Trait(_) | Type::Associated { .. } | Type::EntityRef(..) | Type::EffectErrors(_) => {
            ShapeType::Other(ty.clone())
        }
    }
}

struct FunctionSource<'a> {
    text: SourceText<'a>,
    bundled: bool,
    intrinsics: bool,
}

#[allow(clippy::too_many_arguments)]
fn build_function(
    key: FunctionKey,
    function: &Function,
    source: FunctionSource<'_>,
    model: &mut SemanticModel,
    types: &TypeScope,
    owner: Option<&records::Record>,
    lang_items: &HashMap<LangItem, Type>,
    requirement_named: impl Fn(Name) -> Option<super::def_key::ItemKey>,
) -> FunctionInfo {
    let FunctionSource {
        text: source,
        bundled,
        intrinsics,
    } = source;
    let signature = header(function, source);
    if let Some(name) = &function.name {
        model.declarations.push(Declaration {
            id: DefKey::Function(key),
            span: name.span.clone(),
            signature: signature.to_owned().into(),
            kind: SymbolKind::Function,
        });
    }

    let mut seen_types = HashSet::new();
    let binder = owner.map_or(key, |record| record.key.struct_binder());
    let declarations = owner.map_or(&function.type_parameters, |record| {
        &record.declaration.type_parameters
    });
    let type_parameters: Vec<_> = declarations
        .iter()
        .enumerate()
        .map(|(parameter, name)| {
            if !seen_types.insert(name.text) {
                model
                    .diagnostics
                    .push(Code::DuplicateTypeParameter.diagnostic(
                        format!("type parameter `{}` is declared more than once", name.text),
                        name.span.clone(),
                    ));
            }
            if owner.is_none() {
                model.declarations.push(Declaration {
                    id: DefKey::TypeParameter {
                        owner: binder,
                        index: parameter,
                    },
                    span: name.span.clone(),
                    signature: format!("type parameter {}", name.text).into(),
                    kind: SymbolKind::TypeParameter,
                });
            }
            name.text
        })
        .collect();

    let effect_parameters: Vec<_> = function
        .effect_parameters
        .iter()
        .filter_map(|parameter| {
            if !seen_types.insert(parameter.text) {
                model.report(
                    Code::DuplicateTypeParameter,
                    format!(
                        "`{}` is declared more than once as a generic parameter",
                        parameter.text
                    ),
                    parameter.span.clone(),
                );
                return None;
            }
            let mut effects = EffectSet::default();
            effects.insert_projection(parameter.text);
            Some((parameter.text, effects))
        })
        .collect();
    let effect_scope = (!effect_parameters.is_empty()).then(|| {
        let mut scope = types.clone();
        scope.effects.extend(effect_parameters.iter().cloned());
        scope
    });
    let types = effect_scope.as_ref().unwrap_or(types);
    let bounds = traits::Bounds::resolve(
        &function.constraints,
        &type_parameters,
        key,
        model,
        types,
        lang_items,
    );
    let mut parameters = Vec::new();
    for (parameter_index, parameter) in function.parameters.iter().enumerate() {
        let binding = parameter.binding.as_ref().map(name);
        let binding_id = binding.as_ref().map(|_| DefKey::Parameter {
            owner: key,
            index: parameter_index,
        });
        if let (Some(binding), Some(id)) = (&binding, binding_id) {
            model.declarations.push(Declaration {
                id,
                span: binding.span.clone(),
                signature: parameter_signature(parameter, source).to_owned().into(),
                kind: SymbolKind::Parameter,
            });
        }

        let (label, label_id) = match &parameter.external_label {
            ParameterLabel::Named(label) => {
                let label = name(label);
                let id = DefKey::Label {
                    owner: key,
                    index: parameter_index,
                };
                model.declarations.push(Declaration {
                    id,
                    span: label.span.clone(),
                    signature: parameter_signature(parameter, source).to_owned().into(),
                    kind: SymbolKind::ArgumentLabel,
                });
                (Some(label.text), Some(id))
            }
            ParameterLabel::Implicit => (binding.as_ref().map(|binding| binding.text), binding_id),
            ParameterLabel::Positional(_) => (None, None),
        };

        let receiver = matches!(&parameter.external_label, ParameterLabel::Positional(label) if label.text == "self");
        if parameter.mutable
            && let Some(default) = &parameter.default
        {
            model.report(
                Code::VarParameterDefault,
                "a writable-place parameter cannot have a default value".into(),
                expression_span(default),
            );
        }
        parameters.push(Parameter {
            mutable: parameter.mutable,
            binding,
            binding_id,
            label,
            label_id,
            ty: parameter
                .ty
                .as_ref()
                .and_then(|ty| model.resolve_type(ty, &type_parameters, Some(binder), types)),
            signature_prefix: if receiver {
                if parameter.mutable {
                    "_ var self: "
                } else {
                    "_ self: "
                }
                .to_owned()
            } else {
                parameter
                    .ty
                    .as_ref()
                    .and_then(|ty| source.get(parameter.span.start..ty.span.start))
                    .unwrap_or_default()
                    .to_owned()
            },
            signature_suffix: if receiver {
                String::new()
            } else {
                parameter
                    .ty
                    .as_ref()
                    .and_then(|ty| source.get(ty.span.end..parameter.span.end))
                    .unwrap_or_default()
                    .to_owned()
            },
            has_default: parameter.default.is_some(),
            default_type: Mutex::new(None),
        });
    }

    let mut seen = HashSet::new();
    for parameter in &parameters {
        if let Some(binding) = &parameter.binding
            && !seen.insert(binding.text)
        {
            model.diagnostics.push(Code::DuplicateBinding.diagnostic(
                format!("parameter `{}` is declared more than once", binding.text),
                binding.span.clone(),
            ));
        }
    }

    let mut counts: HashMap<Name, usize> = HashMap::new();
    for parameter in &parameters {
        if let Some(binding) = &parameter.binding {
            *counts.entry(binding.text).or_default() += 1;
        }
    }
    let mut bindings: HashMap<Name, Option<usize>> = HashMap::new();
    for (parameter, info) in parameters.iter().enumerate() {
        if let Some(binding) = &info.binding {
            bindings.insert(
                binding.text,
                (counts[&binding.text] == 1).then_some(parameter),
            );
        }
    }

    let return_type = function
        .return_type
        .as_ref()
        .and_then(|ty| model.resolve_type(ty, &type_parameters, Some(binder), types));

    let error_type = function
        .error_type
        .as_ref()
        .and_then(|ty| model.resolve_type(ty, &type_parameters, Some(binder), types));
    let role =
        if bundled && (function.body.is_none() || function.phase == ast::CallablePhase::Literal) {
            CallableRole::resolve(&function.annotations, model)
        } else {
            None
        };
    let contracts = if function.annotations.is_empty() {
        Vec::new()
    } else {
        let slots: Vec<_> = parameters
            .iter()
            .map(|parameter| contracts::Slot {
                name: parameter.binding.as_ref().map(|binding| binding.text),
                ty: parameter.ty.as_ref(),
            })
            .collect();
        let (contracts, diagnostics) = contracts::decode(
            types.contract_schema(),
            &function.annotations,
            &slots,
            return_type.as_ref(),
            core::bodyless_kind(function, intrinsics, false) == Some(core::BodylessKind::Intrinsic),
            |ty| model.resolve_type(ty, &type_parameters, Some(binder), types),
        );
        model.diagnostics.extend(diagnostics);
        contracts
    };
    let effect_clause = function
        .effects
        .as_ref()
        .map(|effects| model.resolve_effects(effects, &type_parameters, Some(binder), types));
    let resource_result = match function.phase {
        ast::CallablePhase::Loader => Some(LangItem::CodeObject),
        ast::CallablePhase::Searcher => Some(LangItem::Resource),
        _ => None,
    };
    if let Some(role) = resource_result
        && (return_type.as_ref() != lang_items.get(&role)
            || return_type.is_none()
            || function.body.is_none()
            || effect_clause
                .as_ref()
                .is_some_and(|effects| effects.may_suspend() || !effects.projections.is_empty()))
    {
        model.report(
            Code::ResourceCallable,
            format!("a resource callable requires a body returning its declared `{}` role and may only throw", role.name()),
            function.name.as_ref().map_or(function.span.clone(), |name| name.span.clone()),
        );
    }
    if function.phase == ast::CallablePhase::Literal
        && (!matches!(parameters.as_slice(), [parameter]
            if parameter.label.is_none() && parameter.binding.is_some()
                && !parameter.mutable && !parameter.has_default
                && LangItem::LITERAL_INPUTS.iter().any(|role| lang_items.get(role)
                    .is_some_and(|ty| parameter.ty.as_ref() == Some(ty))))
            || return_type.is_none()
            || function.body.is_none()
            || effect_clause
                .as_ref()
                .is_some_and(|effects| effects.may_suspend() || !effects.projections.is_empty()))
    {
        model.report(
            Code::LiteralDeclaration,
            "a literal callable requires a body, a return type, and one unlabeled source literal parameter; only throws are allowed".into(),
            function.name.as_ref().map_or(function.span.clone(), |name| name.span.clone()),
        );
    }
    let projections: Vec<_> = bounds.effect_projections(&type_parameters).collect();
    if !projections.is_empty() {
        model.effect_completions.push((
            function.span.clone(),
            projections
                .iter()
                .map(|(subject, effect, _)| (*subject, *effect))
                .collect(),
        ));
    }
    if let Some(projection) = function
        .effects
        .as_ref()
        .and_then(|spec| spec.projection.as_ref())
        && let Some((subject, member)) = projection.text.as_str().split_once("::")
    {
        if let Some((_, effect, owner)) = projections
            .iter()
            .find(|(name, effect, _)| name.as_str() == subject && effect.as_str() == member)
        {
            model.reference_effect(
                *effect,
                projection.span.end - member.len()..projection.span.end,
                *owner,
            );
        } else {
            model.report(
                Code::UnknownEffect,
                format!(
                    "unknown associated effect `{}` in the function bounds",
                    projection.text
                ),
                projection.span.clone(),
            );
        }
    }
    let return_type = owner
        .map(|record| {
            let arguments = type_parameters
                .iter()
                .enumerate()
                .map(|(index, name)| Type::Parameter {
                    function: Arc::new(binder),
                    index,
                    name: *name,
                })
                .collect();
            record.ty.with_nominal_arguments(arguments)
        })
        .or(return_type);
    let requires_clause = if function.requires.is_empty() {
        None
    } else {
        Some(resolve_requires_clause(
            &function.requires,
            model,
            requirement_named,
        ))
    };
    FunctionInfo {
        phase: function.phase,
        comptime: false,
        prefers_specific_overload: false,
        public: function.public,
        type_parameters,
        effect_parameters,
        parameters,
        bindings,
        return_type,
        owner: owner.map(|record| record.key),
        definition: DefKey::Function(key),
        body: BodyKey::Function(key),
        error_type,
        effect_clause,
        requires_clause,
        trait_effect_bound: None,
        bounds,
        role,
        const_intrinsic: if intrinsics && function.body.is_none() {
            core::annotation(&function.annotations, "compiler::intrinsic")
                .and_then(crate::eval::Intrinsic::compile_time)
        } else {
            None
        },
        contracts,
    }
}

impl SemanticModel {
    /// Discharge the provided requirement from the action's effect binder and check the value.
    fn check_provide_one(
        &mut self,
        arguments: &[Argument],
        slots: &[usize],
        observed_arguments: &[Option<Type>],
        effect_arguments: &mut [(Name, EffectSet)],
        call_span: Range<usize>,
        scope: Scope<'_>,
    ) {
        let requirement_arg = slots
            .iter()
            .position(|&slot| slot == 0)
            .and_then(|index| arguments.get(index));
        let value_arg = slots
            .iter()
            .position(|&slot| slot == 1)
            .and_then(|index| arguments.get(index));
        let action_index = slots.iter().position(|&slot| slot == 2);
        let Some(Expr::Name(name)) = requirement_arg.and_then(|argument| argument.value.as_ref())
        else {
            return;
        };
        let Some(DefKey::Item(key)) = scope.resolver.requirement_reference(name.text) else {
            return;
        };
        if let Some(expected) = scope.resolver.requirement_type(key) {
            let actual = slots
                .iter()
                .position(|&slot| slot == 1)
                .and_then(|index| observed_arguments.get(index).cloned().flatten());
            if let Some(actual) = actual.as_ref()
                && !actual.inhabits(expected)
                && actual != expected
            {
                self.report(
                    Code::RequirementProviderType,
                    format!(
                        "provider has type `{actual}`, but requirement `{}` expects `{expected}`",
                        key.name
                    ),
                    value_arg
                        .map(|argument| argument.span.clone())
                        .unwrap_or_else(|| call_span.clone()),
                );
            }
        }
        let action_effects = action_index
            .and_then(|index| observed_arguments.get(index).and_then(Option::as_ref))
            .and_then(|ty| match ty {
                Type::Function(action) => Some(action.effects.clone()),
                _ => None,
            });
        let used = action_effects
            .as_ref()
            .is_some_and(|effects| effects.requirements.contains(&key))
            || effect_arguments
                .iter()
                .any(|(_, effects)| effects.requirements.contains(&key));
        for (_, effects) in effect_arguments.iter_mut() {
            *effects = effects.satisfy(key);
        }
        if let Some(action_effects) = action_effects {
            for (_, effects) in effect_arguments.iter_mut() {
                effects.merge(&action_effects.satisfy(key));
            }
        }
        if !used {
            self.report(
                Code::RequirementUnusedProvide,
                format!("this `provide` never looks up requirement `{}`", key.name),
                call_span,
            );
        }
    }
}

fn resolve_requires_clause(
    requires: &[ast::Required],
    model: &mut SemanticModel,
    lookup: impl Fn(Name) -> Option<super::def_key::ItemKey>,
) -> Vec<super::def_key::ItemKey> {
    let mut resolved = Vec::with_capacity(requires.len());
    for required in requires {
        match lookup(required.name.text) {
            Some(key) => {
                if resolved.contains(&key) {
                    model.report(
                        Code::DuplicateDeclaration,
                        format!("requirement `{}` is already listed", required.name.text),
                        required.name.span.clone(),
                    );
                    continue;
                }
                model.references.push(Reference {
                    span: required.name.span.clone(),
                    target: DefKey::Item(key),
                    kind: SymbolKind::Requirement,
                });
                resolved.push(key);
            }
            None => {
                model.report(
                    Code::UnknownMember,
                    format!("unknown requirement `{}`", required.name.text),
                    required.name.span.clone(),
                );
            }
        }
    }
    resolved
}

impl SemanticModel {
    /// Record that code in `body` names callable `index`.
    fn use_function(&mut self, body: Body<'_>, target: BodyKey) {
        self.function_uses.push((body.function.body, target));
    }

    fn check_default(
        &mut self,
        expression: &Expr,
        function: &FunctionInfo,
        parameters: usize,
        target_index: usize,
        scope: Scope<'_>,
    ) {
        let body = Body {
            function,
            parameters,
            initializer_body: false,
            pure: true,
            unreachable: false,
            loop_frame: None,
            lambda: None,
            defer_depth: 0,
        };
        let target = &function.parameters[target_index];
        let actual = self.resolve_expected(expression, target.ty.as_ref(), body, scope);
        if matches!(target.ty, Some(Type::Parameter { .. })) {
            *target.default_type.lock().expect("default type lock") = actual
                .clone()
                .filter(|ty| *ty != Type::Builtin(Primitive::Never));
        }
        if let (Some(expected), Some(actual)) = (target.ty.as_ref(), actual)
            && !matches!(expected, Type::Parameter { .. })
            && !scope.accepts(&actual, expected, function)
        {
            self.report(
                Code::DefaultType,
                format!("expected `{expected}`, found `{actual}`"),
                expression_span(expression),
            );
        }
    }

    fn prepare_arguments(
        &mut self,
        arguments: &[Argument],
        body: Body<'_>,
        scope: Scope<'_>,
        contextual: bool,
    ) -> (bool, Vec<Option<Type>>) {
        let needs_context = |value: &Expr| {
            needs_collection_context(value)
                || matches!(
                    value,
                    Expr::Name(name) if payload_variant_name(name.text.as_str(), scope)
                )
        };
        if !contextual
            && !arguments
                .iter()
                .filter_map(|arg| arg.value.as_ref())
                .any(needs_context)
        {
            return (false, self.argument_types(arguments, body, scope));
        }
        let mut probe = empty_model(&self.core);
        probe.locals.clone_from(&self.locals);
        let types = arguments
            .iter()
            .map(|argument| {
                if argument.is_partial_hole() {
                    return None;
                }
                let value = argument
                    .value
                    .as_ref()
                    .filter(|value| !needs_context(value))?;
                probe.resolve_expression(value, body, scope)
            })
            .collect();
        (true, types)
    }

    fn defers_call_argument(
        &self,
        callee: Option<&Expr>,
        arguments: &[Argument],
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> bool {
        let Some(Expr::Name(name)) = callee else {
            return false;
        };
        if arguments.is_empty()
            || self.has_local(name.text.as_str(), name.span.start)
            || body.function.bindings.contains_key(&name.text)
        {
            return false;
        }
        let family = if let Some((module, member)) = name.text.as_str().rsplit_once("::") {
            scope
                .resolver
                .qualified(module, member.trim())
                .map(Cow::Owned)
        } else {
            scope.resolver.family(name.text)
        };
        family.is_some_and(|family| {
            family.iter().any(|&key| {
                let callable = scope.resolver.function(key);
                !callable.effect_parameters.is_empty()
                    && (0..callable.parameters.len()).any(|slot| callable.defers_argument(slot))
            })
        })
    }

    fn reflection_type_argument(
        &mut self,
        callee: &Expr,
        arguments: &[Argument],
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let [argument] = arguments else { return None };
        argument.label.as_ref()?;
        let (Expr::Name(callee), Some(reference @ Expr::Name(name))) =
            (callee, argument.value.as_ref())
        else {
            return None;
        };
        if self.has_local(callee.text.as_str(), callee.span.start)
            || body.function.bindings.contains_key(&callee.text)
        {
            return None;
        }
        let family = if let Some((module, name)) = callee.text.as_str().rsplit_once("::") {
            Cow::Owned(scope.resolver.qualified(module, name.trim())?)
        } else {
            scope.resolver.family(callee.text)?
        };
        let [target] = family.as_ref() else {
            return None;
        };
        let function = scope.resolver.function(*target);
        if function.const_intrinsic != Some(crate::eval::Intrinsic::ReflectAttributes)
            || self.has_local(name.text.as_str(), name.span.start)
            || body.function.bindings.contains_key(&name.text)
            || scope.resolver.pattern_constant(name.text).is_some()
            || scope.resolver.constant(name.text).is_some()
        {
            return None;
        }
        let [parameter] = function.parameters.as_slice() else {
            return None;
        };
        if argument.label.as_ref().map(|label| label.text) != parameter.label {
            return None;
        }
        let expected @ Type::EntityRef(super::ReferenceKind::Type, _) = parameter.ty.as_ref()?
        else {
            return None;
        };
        let mut references = Vec::new();
        let value = entity::read(
            self,
            scope.resolver,
            reference,
            expected,
            None,
            &mut references,
        )
        .ok()?;
        self.references.extend(references);
        self.entity_values.insert(expression_span(reference), value);
        Some(expected.clone())
    }

    fn argument_types(
        &mut self,
        arguments: &[Argument],
        mut body: Body<'_>,
        scope: Scope<'_>,
    ) -> Vec<Option<Type>> {
        arguments
            .iter()
            .map(|argument| {
                if argument.is_partial_hole() {
                    return None;
                }
                let ty = argument
                    .value
                    .as_ref()
                    .and_then(|value| self.resolve_expression(value, body, scope));
                body.unreachable |= ty == Some(Type::Builtin(Primitive::Never));
                ty
            })
            .collect()
    }

    fn contextual_arguments(
        &mut self,
        arguments: &[Argument],
        mut body: Body<'_>,
        scope: Scope<'_>,
        target: &FunctionInfo,
        slots: &[usize],
        substitutions: &[Option<Type>],
    ) -> Vec<Option<Type>> {
        let contracts =
            if target.contracts.is_empty() || arguments.iter().any(Argument::is_partial_hole) {
                Contracts::default()
            } else {
                scope.resolver.contracts(target.body)
            };
        arguments
            .iter()
            .zip(slots)
            .map(|(argument, &slot)| {
                let expected = target.parameters[slot]
                    .ty
                    .as_ref()
                    .map(|ty| ty.partially_substitute(substitutions));
                if argument.is_partial_hole() {
                    return None;
                }
                let resolved = argument.value.as_ref().and_then(|value| {
                    self.resolve_argument(
                        value,
                        expected.as_ref(),
                        body,
                        scope,
                        LambdaInvocation {
                            in_place: contracts.invocation(slot).is_some(),
                            infer_effects: expected.as_ref().is_some_and(|ty| {
                                super::inference::captures_callback_effects(target, ty)
                            }),
                            implicit_thunk: target.defers_argument(slot)
                                && contracts.invocation(slot)
                                    == Some(contracts::InvocationCount::ExactlyOnce),
                        },
                    )
                });
                body.unreachable |= resolved == Some(Type::Builtin(Primitive::Never));
                resolved
            })
            .collect()
    }

    fn probe_contextual_arguments(
        &self,
        call: CallSite<'_>,
        body: Body<'_>,
        scope: Scope<'_>,
        target: &FunctionInfo,
        slots: &[usize],
    ) -> Result<(Vec<Option<Type>>, Vec<Diagnostic>), super::inference::Mismatch> {
        let coerce = |actual: &Type, expected: &_| scope.coercion(actual, expected, body.function);
        let eager_types;
        let probe_types = if !target.effect_parameters.is_empty() {
            eager_types = call
                .argument_types
                .iter()
                .zip(slots)
                .map(|(actual, &slot)| {
                    if target.defers_argument(slot) && !matches!(actual, Some(Type::Function(_))) {
                        None
                    } else {
                        actual.clone()
                    }
                })
                .collect::<Vec<_>>();
            &eager_types
        } else {
            call.argument_types
        };
        let mut substitutions = super::inference::infer_arguments(
            target,
            call.explicit_types,
            probe_types,
            slots,
            &coerce,
        )?;
        loop {
            let mut probe = empty_model(&self.core);
            probe.locals.clone_from(&self.locals);
            let types = probe.contextual_arguments(
                call.arguments,
                body,
                scope,
                target,
                slots,
                &substitutions,
            );
            if probe
                .diagnostics
                .iter()
                .any(|d| d.code == Code::CollectionInference)
            {
                let more = super::inference::infer_arguments(
                    target,
                    call.explicit_types,
                    &types,
                    slots,
                    &coerce,
                )?;
                if more
                    .iter()
                    .zip(&substitutions)
                    .any(|(new, old)| new.is_some() && old.is_none())
                {
                    substitutions = more
                        .into_iter()
                        .zip(substitutions)
                        .map(|(new, old)| old.or(new))
                        .collect();
                    continue;
                }
            }
            return Ok((types, probe.diagnostics));
        }
    }

    pub(super) fn reference_effect(&mut self, name: Name, span: Range<usize>, owner: ItemKey) {
        self.references.push(Reference {
            span,
            target: DefKey::AssociatedEffect { owner, name },
            kind: SymbolKind::Reference,
        });
    }

    fn apply_effect_operator(
        &mut self,
        application: &ast::EffectApplication,
        operator: super::builtins::EffectOperator,
        types: &dyn TypeLookup,
    ) -> Option<EffectSet> {
        if self.core.effect_operator(application.operator.text) != Some(operator) {
            self.report(
                Code::UnknownEffect,
                format!(
                    "unknown effect operator `{}` in this position",
                    application.operator.text
                ),
                application.operator.span.clone(),
            );
            return None;
        }
        let Some(effect) = types.effect_named(application.operand.text) else {
            self.report(
                Code::UnknownEffect,
                format!("unknown effect `{}`", application.operand.text),
                application.operand.span.clone(),
            );
            return None;
        };
        Some(effect.clone())
    }

    pub(super) fn resolve_effects(
        &mut self,
        spec: &ast::EffectSpec,
        parameters: &[Name],
        owner: Option<FunctionKey>,
        types: &dyn TypeLookup,
    ) -> EffectSet {
        if let Some(application) = &spec.application {
            let Some(operator) = self.core.effect_operator(application.operator.text) else {
                self.report(
                    Code::UnknownEffect,
                    format!("unknown effect operator `{}`", application.operator.text),
                    application.operator.span.clone(),
                );
                return EffectSet::default();
            };
            let Some(effect) = self.apply_effect_operator(application, operator, types) else {
                return EffectSet::default();
            };
            return match operator {
                super::builtins::EffectOperator::WithoutErrors => effect.without_errors(),
                super::builtins::EffectOperator::ErrorsOf => {
                    self.report(
                        Code::UnknownEffect,
                        "errors_of is a type operator, not an effect clause".into(),
                        application.operator.span.clone(),
                    );
                    EffectSet::default()
                }
                super::builtins::EffectOperator::Satisfy => {
                    let Some(requirement) = &application.requirement else {
                        self.report(
                            Code::UnknownEffect,
                            "satisfy needs a requirement identity".into(),
                            application.operator.span.clone(),
                        );
                        return EffectSet::default();
                    };
                    if let Some(key) = types.requirement_key(requirement.text) {
                        self.references.push(Reference {
                            span: requirement.span.clone(),
                            target: DefKey::Item(key),
                            kind: SymbolKind::Requirement,
                        });
                        return effect.satisfy(key);
                    }
                    // A RequirementRef parameter (as on `provide`) is discharged at the call.
                    effect
                }
            };
        }
        if let Some(projection) = &spec.projection {
            if let Some(effect) = types.effect_named(projection.text) {
                if let Some(owner) = types.effect_owner(projection.text) {
                    self.reference_effect(projection.text, projection.span.clone(), owner);
                }
                return effect.clone();
            }
            let mut effects = EffectSet::default();
            if projection
                .text
                .as_str()
                .split_once("::")
                .is_some_and(|(subject, _)| parameters.iter().any(|name| name.as_str() == subject))
            {
                effects.insert_projection(projection.text);
            } else {
                self.report(
                    Code::UnknownEffect,
                    format!("unknown effect `{}`", projection.text),
                    projection.span.clone(),
                );
            }
            return effects;
        }
        let mut effects = EffectSet::default();
        effects.suspends = spec.suspends;
        if let Some(ty) = spec
            .errors
            .as_ref()
            .and_then(|errors| self.resolve_type(errors, parameters, owner, types))
        {
            effects.extend(ty.members().iter().filter(|ty| !ty.is_never()).cloned());
        }
        effects
    }

    pub(super) fn resolve_type(
        &mut self,
        ty: &TypeName,
        parameters: &[Name],
        owner: Option<FunctionKey>,
        types: &dyn TypeLookup,
    ) -> Option<Type> {
        match &ty.kind {
            TypeKind::Union { members } => members
                .iter()
                .map(|member| self.resolve_type(member, parameters, owner, types))
                .collect::<Option<Vec<_>>>()
                .map(Type::union),
            TypeKind::Function {
                annotations,
                parameters: slots,
                return_type,
                error_type,
                effects: effect_clause,
                requires,
            } => {
                let parameter_types: Vec<_> = slots
                    .iter()
                    .map(|parameter| {
                        let ty = parameter
                            .ty
                            .as_ref()
                            .and_then(|ty| self.resolve_type(ty, parameters, owner, types))?;
                        let binding = parameter.binding.as_ref().map(|binding| binding.text);
                        let label = match &parameter.external_label {
                            ParameterLabel::Positional(_) => None,
                            ParameterLabel::Named(label) => Some(label.text),
                            ParameterLabel::Implicit => binding,
                        };
                        Some(FunctionParam {
                            mutable: parameter.mutable,
                            label,
                            binding,
                            ty,
                            has_default: false,
                        })
                    })
                    .collect::<Option<_>>()?;
                let return_type = return_type
                    .as_deref()
                    .and_then(|ty| self.resolve_type(ty, parameters, owner, types))?;
                let mut effects = effect_clause
                    .as_deref()
                    .map_or_else(EffectSet::default, |spec| {
                        self.resolve_effects(spec, parameters, owner, types)
                    });
                if let Some(error) = error_type.as_deref() {
                    let ty = self.resolve_type(error, parameters, owner, types)?;
                    for member in ty.members() {
                        if *member != Type::Builtin(Primitive::Never) {
                            effects.insert(member.clone());
                        }
                    }
                }
                for required in requires {
                    match types.requirement_key(required.name.text) {
                        Some(key) => {
                            self.references.push(Reference {
                                span: required.name.span.clone(),
                                target: DefKey::Item(key),
                                kind: SymbolKind::Requirement,
                            });
                            effects.insert_requirement(key);
                        }
                        None => {
                            self.report(
                                Code::UnknownMember,
                                format!("unknown requirement `{}`", required.name.text),
                                required.name.span.clone(),
                            );
                        }
                    }
                }
                let schema = types.contract_schema();
                for annotation in annotations.iter().filter(|annotation| {
                    !schema
                        .signature(annotation)
                        .is_some_and(|signature| signature.function_type)
                }) {
                    self.report(
                        Code::Annotation,
                        "this attribute does not target function types".into(),
                        annotation.name.span.clone(),
                    );
                }
                let slots: Vec<_> = parameter_types
                    .iter()
                    .map(|parameter| contracts::Slot {
                        name: parameter.binding,
                        ty: Some(&parameter.ty),
                    })
                    .collect();
                let (declarations, diagnostics) = contracts::decode(
                    schema,
                    annotations,
                    &slots,
                    Some(&return_type),
                    false,
                    |ty| self.resolve_type(ty, parameters, owner, types),
                );
                self.diagnostics.extend(diagnostics);
                Some(
                    Type::function(parameter_types, return_type, effects)
                        .with_contracts(Contracts::from_declarations(&declarations)),
                )
            }
            TypeKind::Named { .. } => self.resolve_named_type(ty, parameters, owner, types),
            TypeKind::EffectApplication(application) => self
                .apply_effect_operator(
                    application,
                    super::builtins::EffectOperator::ErrorsOf,
                    types,
                )
                .map(|effect| effect.errors_type()),
        }
    }

    fn resolve_named_type(
        &mut self,
        ty: &TypeName,
        parameters: &[Name],
        owner: Option<FunctionKey>,
        types: &dyn TypeLookup,
    ) -> Option<Type> {
        let TypeKind::Named {
            name, arguments, ..
        } = &ty.kind
        else {
            return None;
        };
        let normalized = normalize(name.text.as_str());
        // Explicit imports and local declarations rank above the prelude.
        if let Some(info) = types
            .builtin_alias(&normalized)
            .or_else(|| {
                (types.type_named(&normalized).is_none())
                    .then(|| self.core.info(&normalized))
                    .flatten()
            })
            .cloned()
        {
            let arity = info.parameters.len();
            if arguments.len() != arity {
                self.report(
                    Code::TypeArgumentCount,
                    format!("`{}` expects {arity} type arguments", name.text),
                    ty.span.clone(),
                );
                return None;
            }
            // Type parameters stay source-level bindings even if a bundled type has that name.
            if !parameters.contains(&name.text) || arity > 0 {
                self.references.push(Reference {
                    span: name.span.clone(),
                    target: DefKey::BuiltinType {
                        module: info.module,
                        declaration: info.declaration,
                    },
                    kind: SymbolKind::BuiltinType,
                });
                if arity == 0 {
                    return Some(Type::Builtin(info.primitive));
                }
                let arguments = arguments
                    .iter()
                    .map(|argument| self.resolve_type(argument, parameters, owner, types))
                    .collect::<Option<_>>()?;
                return Some(Type::Applied(info.primitive, arguments));
            }
        }
        if arguments.is_empty()
            && let Some(parameter) = parameters.iter().position(|item| *item == name.text)
        {
            let owner = owner.expect("type parameters belong to a declared function");
            self.references.push(Reference {
                span: name.span.clone(),
                target: DefKey::TypeParameter {
                    owner,
                    index: parameter,
                },
                kind: SymbolKind::TypeParameter,
            });
            return Some(Type::Parameter {
                function: Arc::new(owner),
                index: parameter,
                name: name.text,
            });
        }
        if arguments.is_empty()
            && let Some((subject, name)) = normalized.split_once("::")
            && let Some(index) = parameters.iter().position(|item| item.as_str() == subject)
            && let Some(owner) = owner
        {
            return Some(Type::Associated {
                subject: Some(Box::new(Type::Parameter {
                    function: Arc::new(owner),
                    index,
                    name: parameters[index],
                })),
                name: Name::new(name),
            });
        }
        if let Some(found) = types.type_named(&normalized) {
            if let Some(key) = types.type_alias(&normalized)
                && !matches!(found, Type::Opaque(shape) if shape.key == key)
            {
                if !arguments.is_empty() {
                    self.report(
                        Code::TypeArgumentCount,
                        format!("`{}` does not accept type arguments", name.text),
                        ty.span.clone(),
                    );
                    return None;
                }
                self.references.push(Reference {
                    span: name.span.clone(),
                    target: DefKey::Item(key),
                    kind: SymbolKind::TypeAlias,
                });
                return Some(found.clone());
            }
            return self.resolve_declared_type(ty, found, parameters, owner, types);
        }
        if !arguments.is_empty() {
            self.report(
                Code::TypeArgumentCount,
                format!("`{}` does not accept type arguments", name.text),
                ty.span.clone(),
            );
            return None;
        }
        if self.core.is_builtin_type(name.text.as_str()) {
            self.core.builtin_type(name.text.as_str())
        } else {
            self.core.check_type(&mut self.diagnostics, name);
            None
        }
    }

    fn resolve_declared_type(
        &mut self,
        ty: &TypeName,
        found: &Type,
        parameters: &[Name],
        owner: Option<FunctionKey>,
        types: &dyn TypeLookup,
    ) -> Option<Type> {
        let TypeKind::Named {
            name,
            arguments,
            associated,
        } = &ty.kind
        else {
            return Some(found.clone());
        };
        match found {
            Type::Trait(shape) => {
                if arguments.is_empty() && associated.is_empty() && !shape.arguments.is_empty() {
                    return Some(found.clone());
                }
                if arguments.len() != shape.arity {
                    self.report(
                        Code::TypeArgumentCount,
                        format!("`{}` expects {} type arguments", name.text, shape.arity),
                        ty.span.clone(),
                    );
                    return None;
                }
                self.references.push(Reference {
                    span: name.span.clone(),
                    target: DefKey::Item(shape.key),
                    kind: SymbolKind::Trait,
                });
                let mut trait_type = (**shape).clone();
                trait_type.arguments = arguments
                    .iter()
                    .map(|arg| self.resolve_type(arg, parameters, owner, types))
                    .collect::<Option<_>>()?;
                let mut seen = HashSet::new();
                for (label, actual) in associated {
                    let slot = label.text;
                    if !seen.insert(slot) {
                        self.report(
                            Code::TraitAssociatedArgument,
                            format!("duplicate associated argument `{slot}`"),
                            label.span.clone(),
                        );
                        continue;
                    }
                    match actual {
                        ast::AssociatedArgument::Type(value)
                            if shape.type_slots.contains(&slot) =>
                        {
                            let value = self.resolve_type(value, parameters, owner, types)?;
                            trait_type.associated_types.push((slot, value));
                        }
                        ast::AssociatedArgument::Effect(spec)
                            if shape.effect_slots.contains(&slot) =>
                        {
                            let effects = self.resolve_effects(spec, parameters, owner, types);
                            if !effects.is_empty() {
                                trait_type.associated_effects.push((slot, effects));
                            }
                        }
                        _ => self.report(
                            Code::TraitAssociatedArgument,
                            format!("`{slot}` is not an associated item of this kind"),
                            label.span.clone(),
                        ),
                    }
                }
                trait_type
                    .associated_types
                    .sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
                trait_type
                    .associated_effects
                    .sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
                Some(Type::Trait(Arc::new(trait_type)))
            }
            Type::Struct(enumeration) | Type::Enum(enumeration) | Type::Opaque(enumeration) => {
                if arguments.is_empty() && !enumeration.arguments.is_empty() {
                    return Some(found.clone());
                }
                if arguments.len() != enumeration.arity {
                    self.report(
                        Code::TypeArgumentCount,
                        format!(
                            "`{}` expects {} type arguments",
                            name.text, enumeration.arity
                        ),
                        ty.span.clone(),
                    );
                    return None;
                }
                self.references.push(Reference {
                    span: name.span.clone(),
                    target: DefKey::Item(enumeration.key),
                    kind: match found {
                        Type::Struct(_) => SymbolKind::Struct,
                        Type::Enum(_) => SymbolKind::Enum,
                        _ => SymbolKind::TypeAlias,
                    },
                });
                let arguments = arguments
                    .iter()
                    .map(|argument| self.resolve_type(argument, parameters, owner, types))
                    .collect::<Option<_>>()?;
                let result = found.with_nominal_arguments(arguments);
                if matches!(result, Type::Opaque(_)) {
                    self.opaque_type_uses
                        .push((result.clone(), ty.span.clone(), owner));
                }
                Some(result)
            }
            _ => Some(found.clone()),
        }
    }

    fn resolve_dollar(
        &mut self,
        kind: DollarKind,
        span: Range<usize>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        match kind {
            DollarKind::Implicit(index) => {
                let name = Text {
                    text: implicit_parameter_name(index),
                    span: span.clone(),
                };
                self.check_var_capture(&name, body);
                if let Some(ty) = self.resolve_local(&name) {
                    return ty;
                }
                self.report(
                    Code::ImplicitParameter,
                    format!("`${index}` is not a parameter of the nearest lambda"),
                    span,
                );
                None
            }
            DollarKind::Topic => {
                if let Some(pipe) = scope.pipe {
                    return pipe.clone();
                }
                self.report(
                    Code::PipelineTopic,
                    "`$$` is only valid in a pipeline stage".into(),
                    span,
                );
                None
            }
            DollarKind::Hole => {
                self.report(
                    Code::PartialHole,
                    "`$` is only valid as a call argument".into(),
                    span,
                );
                None
            }
        }
    }

    fn resolve_argument(
        &mut self,
        value: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
        invocation: LambdaInvocation,
    ) -> Option<Type> {
        if (invocation.in_place || invocation.infer_effects)
            && matches!(expected, Some(Type::Function(_)))
        {
            match value {
                Expr::Block(block) if !block.is_interpolation() => {
                    return self.resolve_lambda(&[], block, expected, body, scope, invocation);
                }
                Expr::Lambda {
                    parameters,
                    body: lambda,
                    ..
                } => {
                    return self
                        .resolve_lambda(parameters, lambda, expected, body, scope, invocation);
                }
                _ => {}
            }
        }
        let captured = self.effects.len();
        let context = if invocation.implicit_thunk
            && let Some(Type::Function(function)) = expected
            && !matches!(value, Expr::Name(_))
        {
            Some(&function.return_type).filter(|ty| !ty.contains_hole())
        } else {
            expected
        };
        let result = self.resolve_expected(value, context, body, scope)?;
        if invocation.implicit_thunk && !matches!(result, Type::Function(_)) {
            let effects = self.capture_callback_effects(captured, scope);
            return Some(Type::function(Vec::new(), result, effects));
        }
        Some(result)
    }

    fn capture_callback_effects(&mut self, start: usize, scope: Scope<'_>) -> EffectSet {
        let mut effects = EffectSet::default();
        for effect in &self.effects[start..] {
            let declared = effect
                .target
                .value_errors
                .clone()
                .or_else(|| scope.resolver.callback_effects(effect.target.id))
                .unwrap_or_else(|| {
                    super::effects::declared(scope.resolver.function(effect.target.id))
                });
            effects.merge(&effect.target.apply_effects(&declared));
        }
        // Keep the call sites for runtime lowering of in-place bodies such as `expect_throws`.
        self.in_place_effects.extend(self.effects.drain(start..));
        effects
    }

    fn resolve_lambda(
        &mut self,
        parameters: &[crate::syntax::ast::Parameter],
        block: &Block,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
        invocation: LambdaInvocation,
    ) -> Option<Type> {
        let Some(Type::Function(function_ty)) = expected else {
            self.report(
                Code::UntypedLambda,
                "this lambda needs an expected function type".into(),
                block.span.clone(),
            );
            return None;
        };
        self.lambda_bodies.push(block.span.clone());
        let implicit = implicit_indices_in_block(block);
        if !parameters.is_empty() && !implicit.is_empty() {
            self.report(
                Code::MixedLambdaParameters,
                "a lambda cannot mix explicit parameters with `$n`".into(),
                block.span.clone(),
            );
        }
        let arity = function_ty.parameters.len();
        if !parameters.is_empty() && parameters.len() != arity {
            self.report(
                Code::LambdaArity,
                format!("expected {arity} parameters, found {}", parameters.len()),
                block.span.clone(),
            );
        }
        if let Some(&index) = implicit.iter().next_back()
            && index as usize >= arity
        {
            self.report(
                Code::LambdaArity,
                format!("`${index}` is past the expected arity {arity}"),
                block.span.clone(),
            );
        }
        let parameter_depth = body.lambda.map_or(1, |frame| frame.depth + 1);
        let visible = block.span.start..block.scope_end;
        if parameters.is_empty() {
            for (index, parameter) in function_ty.parameters.iter().enumerate() {
                self.declare_scoped_parameter(
                    Text {
                        text: implicit_parameter_name(index as u32),
                        span: block.span.start..block.span.start,
                    },
                    Some(parameter.ty.clone()),
                    visible.clone(),
                    body,
                    parameter.mutable.then_some(parameter_depth),
                );
            }
        } else {
            for (index, parameter) in parameters.iter().enumerate() {
                let expected = function_ty.parameters.get(index);
                let Some(name) = parameter.binding.clone() else {
                    continue;
                };
                if expected.is_some_and(|expected| expected.mutable != parameter.mutable) {
                    self.report(
                        Code::LambdaParameterMode,
                        "the lambda parameter must have the same writable mode as its expected parameter".into(),
                        parameter.span.clone(),
                    );
                }
                self.declare_scoped_parameter(
                    name,
                    expected.map(|parameter| parameter.ty.clone()),
                    visible.clone(),
                    body,
                    expected
                        .filter(|parameter| parameter.mutable)
                        .map(|_| parameter_depth),
                );
            }
        }
        if !function_ty.contracts.is_empty() {
            let mut names: Vec<_> = function_ty
                .parameters
                .iter()
                .enumerate()
                .map(|(slot, _)| {
                    if parameters.is_empty() {
                        Some(implicit_parameter_name(slot as u32))
                    } else {
                        parameters
                            .get(slot)
                            .and_then(|parameter| parameter.binding.as_ref())
                            .map(|binding| binding.text)
                    }
                })
                .collect();
            names.extend(body.function.bindings.keys().copied().map(Some));
            names.extend(
                self.visible_locals(block.span.start)
                    .map(|local| Some(local.name)),
            );
            for guarantee in function_ty.contracts.iter() {
                let slot = contracts::proof::slot_of(guarantee);
                let ty = function_ty
                    .parameters
                    .get(slot)
                    .map(|parameter| &parameter.ty);
                if let Some(diagnostic) = contracts::proof::verify(
                    guarantee,
                    &names,
                    ty,
                    block,
                    scope.resolver,
                    &self.core,
                    block.span.clone(),
                ) {
                    self.diagnostics.push(diagnostic);
                }
            }
        }
        let refinements: Vec<_> = scope
            .refinements
            .iter()
            .filter(|fact| invocation.in_place || !fact.can_change())
            .cloned()
            .collect();
        let lambda_scope = Scope {
            pipe: None,
            refinements: &refinements,
            ..scope
        };
        let lambda = control_flow::LambdaFrame::new(
            body.lambda,
            Some(&function_ty.return_type),
            invocation.in_place,
            body.defer_depth,
            block.span.start,
        );
        let body = Body {
            lambda: Some(&lambda),
            ..body
        };
        let effect_start = self.effects.len();
        let result = self.resolve_block(block, body, lambda_scope, Some(&function_ty.return_type));
        let effects = if invocation.infer_effects {
            self.capture_callback_effects(effect_start, scope)
        } else {
            function_ty.effects.clone()
        };
        if function_ty.return_type.contains_hole() {
            if let Some(actual) = self.join_lambda_gives(&lambda, result) {
                return Some(
                    Type::function(function_ty.parameters.clone(), actual, effects.clone())
                        .with_contracts(function_ty.contracts.clone()),
                );
            }
            return expected.cloned();
        }
        if let (Some(actual), expected_return) = (result.as_ref(), &function_ty.return_type)
            && !scope.accepts(actual, expected_return, body.function)
        {
            self.report(
                Code::ReturnType,
                format!("expected `{expected_return}`, found `{actual}`"),
                block
                    .tail
                    .as_ref()
                    .map(expression_span)
                    .unwrap_or_else(|| block.span.clone()),
            );
        }
        if invocation.infer_effects {
            Some(
                Type::function(
                    function_ty.parameters.clone(),
                    function_ty.return_type.clone(),
                    effects,
                )
                .with_contracts(function_ty.contracts.clone()),
            )
        } else {
            expected.cloned()
        }
    }

    fn declare_scoped_binding(
        &mut self,
        name: Text,
        ty: Option<Type>,
        visible: Range<usize>,
        body: Body<'_>,
    ) {
        self.declare_scoped_parameter(name, ty, visible, body, None);
    }

    fn declare_scoped_parameter(
        &mut self,
        name: Text,
        ty: Option<Type>,
        visible: Range<usize>,
        body: Body<'_>,
        var_parameter_depth: Option<usize>,
    ) {
        let kind = if var_parameter_depth.is_some() {
            BindingKind::Var
        } else {
            BindingKind::Let
        };
        let owner = body.function.body;
        let id = DefKey::Local {
            owner,
            index: self
                .locals
                .iter()
                .filter(|local| {
                    matches!(local.key, DefKey::Local { owner: other, .. } if other == owner)
                })
                .count(),
        };
        let declaration = self.declarations.len();
        self.declare_binding(&name, ty.clone(), kind, id);
        self.locals.push(Local {
            key: id,
            name: name.text,
            visible,
            declaration,
            ty,
            kind,
            var_parameter_depth,
            let_keyword: None,
            type_annotation: None,
            show_type_hint: false,
        });
    }

    fn resolve_block(
        &mut self,
        block: &Block,
        body: Body<'_>,
        scope: Scope<'_>,
        expected: Option<&Type>,
    ) -> Option<Type> {
        for (_, annotations) in &block.statement_annotations {
            scope
                .resolver
                .check_attributes(self, annotations, AttributeTarget::Statement);
        }
        let mut declared = HashSet::new();
        let mut defers = Vec::new();
        let mut diverges = false;
        let mut refinements = scope.refinements.to_vec();
        for (index, statement) in block.statements.iter().enumerate() {
            let scope = Scope {
                refinements: &refinements,
                ..scope
            };
            let writes_before = self.place_writes.len();
            let mut continuation = Vec::new();
            let statement_span = match statement {
                Statement::Binding(binding) => &binding.span,
                Statement::While(loop_) => &loop_.span,
                Statement::For(loop_) => &loop_.span,
                Statement::Defer(defer) => &defer.span,
                Statement::Assignment { span, .. } | Statement::Expression { span, .. } => span,
            };
            if diverges && !body.unreachable {
                self.unreachable(statement_span.clone());
            }
            let body = Body {
                unreachable: body.unreachable || diverges,
                ..body
            };
            let result = match statement {
                Statement::While(loop_) => self.resolve_while(loop_, body, scope),
                Statement::For(loop_) => self.resolve_for(loop_, body, scope),
                Statement::Defer(defer) => {
                    defers.push(defer::Registration {
                        declaration: defer,
                        effect_start: self.effects.len(),
                        reached: !body.unreachable,
                        refinements: scope
                            .refinements
                            .iter()
                            .filter(|fact| !fact.can_change())
                            .cloned()
                            .collect(),
                    });
                    Some(Type::Builtin(Primitive::Unit))
                }
                Statement::Binding(binding) => {
                    let diagnostics_before = self.diagnostics.len();
                    let (ty, actual) = self.binding_type(binding, body, scope);
                    if let Some(value) = &binding.value {
                        continuation = self.facts_for(value).on_return;
                    }
                    if let Some(branch) = &binding.else_branch {
                        let body = Body {
                            unreachable: body.unreachable
                                || actual.as_ref().is_some_and(Type::is_never),
                            ..body
                        };
                        let never = Type::Builtin(Primitive::Never);
                        if let Some(ty) = self.resolve_block(branch, body, scope, Some(&never))
                            && !ty.is_never()
                        {
                            self.report(
                                Code::LetElseMustDiverge,
                                format!("the `else` block must have type `Never`, found `{ty}`"),
                                branch
                                    .tail
                                    .as_ref()
                                    .map_or_else(|| branch.span.clone(), expression_span),
                            );
                        }
                    }
                    let show_type_hint = binding.kind == BindingKind::Let
                        && binding.ty.is_none()
                        && actual
                            .as_ref()
                            .is_some_and(|ty| *ty != Type::Builtin(Primitive::Never))
                        && self.diagnostics.len() == diagnostics_before;
                    if let Some(pattern) = &binding.pattern {
                        self.resolve_binding_pattern(
                            pattern,
                            ty.as_ref(),
                            PatternScope {
                                body,
                                scope,
                                visible: binding.span.end..block.scope_end,
                                bindings: &mut declared,
                            },
                            if binding.else_branch.is_none() {
                                PatternRequirement::Binding
                            } else {
                                PatternRequirement::Conditional
                            },
                        );
                    } else if let Some(name) = &binding.name {
                        if declared.insert(name.text) {
                            let owner = body.function.body;
                            let id = DefKey::Local {
                                owner,
                                index: self
                                    .locals
                                    .iter()
                                    .filter(|local| {
                                        matches!(local.key, DefKey::Local { owner: other, .. } if other == owner)
                                    })
                                    .count(),
                            };
                            let declaration = self.declarations.len();
                            self.declare_binding(name, ty.clone(), binding.kind, id);
                            self.locals.push(Local {
                                key: id,
                                name: name.text,
                                visible: binding.span.end..block.scope_end,
                                declaration,
                                ty,
                                kind: binding.kind,
                                var_parameter_depth: None,
                                let_keyword: (binding.kind == BindingKind::Let)
                                    .then_some(binding.span.start..binding.span.start + 3),
                                type_annotation: binding.ty.as_ref().map(|ty| ty.span.clone()),
                                show_type_hint,
                            });
                        } else {
                            self.report(
                                Code::DuplicateBinding,
                                format!("local `{}` is already declared in this block", name.text),
                                name.span.clone(),
                            );
                        }
                    }
                    actual
                }
                Statement::Assignment { target, value, .. } => {
                    if let Some(target) = target {
                        self.track_write(target, body);
                    }
                    let place = target
                        .as_ref()
                        .map(|target| self.place(target, body, scope));
                    let body = Body {
                        unreachable: body.unreachable
                            || place.as_ref().is_some_and(|(ty, _)| {
                                *ty == Some(Type::Builtin(Primitive::Never))
                            }),
                        ..body
                    };
                    let expected = place.as_ref().and_then(|(ty, _)| ty.as_ref());
                    let actual = value
                        .as_ref()
                        .and_then(|value| self.resolve_expected(value, expected, body, scope));
                    if let (Some(target), Some((expected, writable))) = (target, place.as_ref()) {
                        if expected.is_some() && !*writable {
                            self.report(
                                Code::ImmutableAssignment,
                                "assignment requires a writable binding and writable fields".into(),
                                expression_span(target),
                            );
                        }
                        if let (Some(expected), Some(actual), Some(value)) =
                            (expected.as_ref(), actual.as_ref(), value)
                            && !scope.accepts(actual, expected, body.function)
                        {
                            self.report(
                                Code::AssignmentType,
                                format!("expected `{expected}`, found `{actual}`"),
                                expression_span(value),
                            );
                        }
                    }
                    if place
                        .as_ref()
                        .is_some_and(|(ty, _)| *ty == Some(Type::Builtin(Primitive::Never)))
                    {
                        Some(Type::Builtin(Primitive::Never))
                    } else {
                        actual
                    }
                }
                Statement::Expression { value, .. } => match value {
                    Some(value @ Expr::If { .. }) => {
                        let (ty, facts) = self.resolve_conditional(value, None, body, scope);
                        continuation = facts;
                        ty
                    }
                    Some(value) => {
                        let ty = self.resolve_expression(value, body, scope);
                        continuation = self.facts_for(value).on_return;
                        ty
                    }
                    None => None,
                },
            };
            if !diverges && result == Some(Type::Builtin(Primitive::Never)) {
                self.block_cutoffs.push(super::model::BlockCutoff {
                    block: block.span.clone(),
                    reachable_statements: index + 1,
                    dead_from: statement_span.end,
                });
                diverges = true;
            }
            if !continuation.is_empty() {
                refinements = narrowing::with_facts(&refinements, &continuation);
            }
            refinements.retain(|fact| !fact.touches(&self.place_writes[writes_before..]));
        }
        let scope = Scope {
            refinements: &refinements,
            ..scope
        };
        let result = match &block.tail {
            Some(tail) => {
                if diverges && !body.unreachable {
                    self.unreachable(expression_span(tail));
                }
                self.resolve_expected(
                    tail,
                    expected,
                    Body {
                        unreachable: body.unreachable || diverges,
                        ..body
                    },
                    scope,
                )
            }
            None => Some(Type::Builtin(Primitive::Unit)),
        };
        self.finish_deferred_cleanups(&block.span, &defers, body, scope);
        if diverges {
            Some(Type::Builtin(Primitive::Never))
        } else {
            result
        }
    }

    fn unreachable(&mut self, span: Range<usize>) {
        self.report(
            Code::UnreachableCode,
            "this code is unreachable".into(),
            span,
        );
    }

    fn binding_type(
        &mut self,
        binding: &Binding,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> (Option<Type>, Option<Type>) {
        let expected = binding.ty.as_ref().and_then(|ty| {
            self.resolve_type(
                ty,
                &body.function.type_parameters,
                body.function.type_parameter_owner(),
                scope.resolver,
            )
        });
        let mut actual = None;
        if let Some(value) = &binding.value {
            if binding.kind == BindingKind::Const && !self.constant_expression(value, body, scope) {
                self.report(
                    Code::NonconstantInitializer,
                    "const requires a literal or an earlier constant".into(),
                    expression_span(value),
                );
                let mut probe = empty_model(&self.core);
                probe.locals.clone_from(&self.locals);
                probe.resolve_expected(
                    value,
                    expected.as_ref(),
                    Body { pure: true, ..body },
                    scope,
                );
                // The nonconstant error already rejects this initializer. Retain its suspension
                // information so the caller can also diagnose calls that may suspend here.
                for mut effect in probe.effects {
                    effect.target.handles_errors = true;
                    self.effects.push(effect);
                }
            } else {
                if binding.ty.is_some()
                    && matches!(value, Expr::TypedLiteral { .. } | Expr::TypedText { .. })
                {
                    self.report(
                        Code::TypedLiteralAnnotation,
                        "a binding initialized directly by a typed literal cannot have a type annotation"
                            .into(),
                        expression_span(value),
                    );
                }
                actual = self.resolve_expected(value, expected.as_ref(), body, scope);
                if expected.is_none()
                    && actual.is_none()
                    && let Expr::Name(name) = value
                    && let Some(indices) = scope.resolver.name(name.text)
                    && indices.len() > 1
                {
                    self.report(
                        Code::AmbiguousCall,
                        format!(
                            "`{}` is ambiguous between {} overloads",
                            name.text,
                            indices.len()
                        ),
                        name.span.clone(),
                    );
                }
            }
            if let (Some(expected), Some(actual)) = (expected.as_ref(), actual.as_ref()) {
                if let Some(errors) = actual.throws_beyond(expected) {
                    for error in errors {
                        self.report(
                            Code::EscapingError,
                            escaping_function_message(&error, expected),
                            expression_span(value),
                        );
                    }
                } else if !scope.accepts(actual, expected, body.function) {
                    self.report(
                        Code::BindingType,
                        format!("expected `{expected}`, found `{actual}`"),
                        expression_span(value),
                    );
                }
            }
        }
        (expected.or_else(|| actual.clone()), actual)
    }

    fn constant_expression(&self, expression: &Expr, body: Body<'_>, scope: Scope<'_>) -> bool {
        match expression {
            Expr::Integer(_)
            | Expr::Float(_)
            | Expr::String(_)
            | Expr::Char(_)
            | Expr::Byte(_)
            | Expr::Bytes(_)
            | Expr::TypedText { .. }
            | Expr::TypedLiteral { .. }
            | Expr::Boolean(_)
            | Expr::Unit(_) => true,
            Expr::Name(name) => self
                .visible_locals(name.span.start)
                .find(|local| local.name == name.text)
                .map_or_else(
                    || {
                        !body.function.bindings.contains_key(&name.text)
                            && scope.resolver.constant(name.text).is_some()
                    },
                    |local| local.kind == BindingKind::Const,
                ),
            Expr::VariantShorthand {
                arguments: None, ..
            } => true,
            // An interpolated literal is constant when every hole and label is; its overloads
            // must then be evaluable, which evaluation checks.
            Expr::Block(block) if block.is_interpolation() => {
                block.statements.iter().all(|statement| match statement {
                    Statement::Expression {
                        value: Some(Expr::Call {
                            callee: Some(callee),
                            arguments,
                            ..
                        }),
                        ..
                    } if matches!(callee.as_ref(), Expr::Name(name) if name.text == ast::INTERPOLATE_CALLEE) => {
                        arguments.iter().skip(1).all(|argument| {
                            argument
                                .value
                                .as_ref()
                                .is_some_and(|value| self.constant_expression(value, body, scope))
                        })
                    }
                    _ => true,
                })
            }
            _ => false,
        }
    }

    fn declare_binding(&mut self, binding: &Text, ty: Option<Type>, kind: BindingKind, id: DefKey) {
        if kind == BindingKind::Const && !super::constant_name::is_valid(binding.text.as_str()) {
            self.report(
                super::constant_name::CODE,
                format!("constant `{}` must use SCREAMING_SNAKE_CASE", binding.text),
                binding.span.clone(),
            );
        }
        let keyword = match kind {
            BindingKind::Let => "let",
            BindingKind::Var => "var",
            BindingKind::Const => "const",
        };
        self.declarations.push(Declaration {
            id,
            span: binding.span.clone(),
            signature: match ty {
                Some(ty) => format!("{keyword} {}: {ty}", binding.text).into(),
                None => format!("{keyword} {}", binding.text).into(),
            },
            kind: if matches!(
                id,
                DefKey::Item(ItemKey {
                    kind: ItemKind::Constant,
                    ..
                })
            ) {
                SymbolKind::Constant
            } else {
                SymbolKind::Local
            },
        });
    }

    fn place(
        &mut self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> (Option<Type>, bool) {
        match expression {
            Expr::Name(name) => {
                let writable = self.is_writable_binding(name, body);
                let declared = Scope {
                    refinements: &[],
                    ..scope
                };
                (
                    self.resolve_expression(expression, body, declared),
                    writable,
                )
            }
            Expr::Dollar {
                kind: DollarKind::Implicit(index),
                span,
            } => {
                let name = Text {
                    text: implicit_parameter_name(*index),
                    span: span.clone(),
                };
                self.place(&Expr::Name(name), body, scope)
            }
            Expr::Field { base, name, .. } => {
                let (ty, writable) = self.place(base, body, scope);
                let ty = self.refined_type(base, body, scope).or(ty);
                let (field, mutable) = self.resolve_field(ty, name, scope);
                (field, writable && mutable)
            }
            _ => (self.resolve_expression(expression, body, scope), false),
        }
    }

    fn resolve_field(
        &mut self,
        base: Option<Type>,
        name: &Text,
        scope: Scope<'_>,
    ) -> (Option<Type>, bool) {
        let Some(base) = base else {
            return (None, false);
        };
        if base == Type::Builtin(Primitive::Never) {
            return (Some(base), true);
        }
        let Type::Struct(shape) = &base else {
            self.report(
                Code::UnknownField,
                format!("type `{base}` has no field `{}`", name.text),
                name.span.clone(),
            );
            return (None, false);
        };
        let key = shape.key;
        let builder = scope.resolver.function(BodyKey::Item(key));
        if let Some((field, parameter)) = builder
            .parameters
            .iter()
            .enumerate()
            .find(|(_, field)| field.label == Some(name.text))
        {
            if !scope.resolver.field_visible(key, field) {
                self.report(
                    Code::PrivateMember,
                    format!("field `{}` is private", name.text),
                    name.span.clone(),
                );
                return (None, false);
            }
            self.references.push(Reference {
                span: name.span.clone(),
                target: DefKey::Field {
                    owner: key,
                    index: field,
                },
                kind: SymbolKind::Field,
            });
            let ty = shape.member_type(parameter.ty.as_ref());
            let mutable = scope.resolver.mutable_fields(key).expect("record fields")[field];
            if !shape.arguments.is_empty()
                && let Some(ty) = &ty
            {
                self.field_signatures
                    .push((name.span.clone(), field_signature(name.text, ty, mutable)));
            }
            return (ty, mutable);
        }
        self.report(
            Code::UnknownField,
            format!("type `{base}` has no field `{}`", name.text),
            name.span.clone(),
        );
        (None, false)
    }

    fn has_field(&self, base: Option<&Type>, name: &Text, scope: Scope<'_>) -> bool {
        let Some(base) = base else {
            return false;
        };
        let Type::Struct(shape) = base else {
            return false;
        };
        scope
            .resolver
            .function(BodyKey::Item(shape.key))
            .parameters
            .iter()
            .any(|field| field.label == Some(name.text))
    }

    fn method_value(
        &mut self,
        name: &Text,
        methods: &[BodyKey],
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if let Some(wanted @ Type::Function(_)) = expected {
            let matches: Vec<_> = methods
                .iter()
                .copied()
                .filter_map(|key| {
                    let ty = declared_function_type(scope.resolver.function(key), scope.resolver);
                    (ty.inhabits(wanted) || ty.throws_beyond(wanted).is_some()).then_some((key, ty))
                })
                .collect();
            return match matches.as_slice() {
                [(key, ty)] => {
                    self.use_function(body, *key);
                    self.references.push(Reference {
                        span: name.span.clone(),
                        target: scope.resolver.function(*key).definition,
                        kind: SymbolKind::Function,
                    });
                    Some(ty.clone())
                }
                [] => {
                    self.report(
                        Code::NoMatch,
                        format!(
                            "no overload of `{}` matches the expected function type",
                            name.text
                        ),
                        name.span.clone(),
                    );
                    None
                }
                _ => {
                    self.report(
                        Code::AmbiguousCall,
                        format!(
                            "`{}` is ambiguous between {} overloads",
                            name.text,
                            matches.len()
                        ),
                        name.span.clone(),
                    );
                    None
                }
            };
        }
        self.report(
            Code::NotCallable,
            format!("`{}` is a method; call it with ()", name.text),
            name.span.clone(),
        );
        None
    }

    fn record_member_methods(
        &mut self,
        base: &Expr,
        ty: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) {
        let Some(ty) = ty else {
            return;
        };
        let methods = scope.trait_member_symbols(ty, body.function);
        if !methods.is_empty() {
            self.member_methods
                .push((expression_span(base).end, methods));
        }
    }

    fn call_inherent_method(
        &mut self,
        call: CallSite<'_>,
        base: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let name = call.callee;
        let receiver = self.resolve_expression(base, body, scope);
        self.record_member_methods(base, receiver.as_ref(), body, scope);
        if receiver == Some(Type::Builtin(Primitive::Never)) {
            return receiver;
        }
        let (methods, specialized) = match method_owner(receiver.as_ref()) {
            Some(key) => (scope.resolver.inherent_methods(key, name.text), Vec::new()),
            None => (Vec::new(), Vec::new()),
        };
        let (methods, specialized) = if methods.is_empty() {
            receiver.as_ref().map_or_else(
                || (methods, specialized),
                |receiver| {
                    let via_trait = scope.trait_dispatch(receiver, name.text, body.function);
                    if !via_trait.0.is_empty() {
                        via_trait
                    } else {
                        scope.operation_bound_dispatch(receiver, name.text.as_str(), body.function)
                    }
                },
            )
        } else {
            (methods, specialized)
        };
        if methods.is_empty() {
            if self.has_field(receiver.as_ref(), name, scope) {
                self.report(
                    Code::NotCallable,
                    format!("`{}` is a field, not a method", name.text),
                    name.span.clone(),
                );
            } else {
                let ty = receiver
                    .as_ref()
                    .map_or_else(|| "?".to_owned(), ToString::to_string);
                let diagnostic = Code::UnknownMethod.diagnostic(
                    format!("no method `{}` on `{ty}`", name.text),
                    name.span.clone(),
                );
                if let (Some(Type::Trait(trait_type)), Expr::Name(binding)) = (&receiver, base) {
                    self.collection_storage_fix(trait_type, binding, name.text, scope, &diagnostic);
                }
                self.diagnostics.push(diagnostic);
            }
            return None;
        }
        let mut call_arguments = Vec::with_capacity(call.arguments.len() + 1);
        call_arguments.push(Argument {
            span: 0..0,
            label: None,
            value: Some(base.clone()),
        });
        call_arguments.extend_from_slice(call.arguments);
        let mut types = Vec::with_capacity(call.argument_types.len() + 1);
        types.push(receiver);
        types.extend_from_slice(call.argument_types);
        self.resolve_candidates(
            CallSite {
                callee: name,
                span: call.span,
                arguments: &call_arguments,
                argument_types: &types,
                contextual: call.contextual,
                explicit_types: call.explicit_types,
            },
            body,
            scope,
            &methods,
            CallKind::Ordinary,
            &specialized,
        )
    }

    pub(super) fn report(&mut self, code: Code, message: String, span: Range<usize>) {
        self.diagnostics.push(code.diagnostic(message, span));
    }

    fn resolve_local(&mut self, name: &Text) -> Option<Option<Type>> {
        let local = self
            .visible_locals(name.span.start)
            .find(|local| local.name == name.text)?;
        let (key, ty) = (local.key, local.ty.clone());
        self.references.push(Reference {
            span: name.span.clone(),
            target: key,
            kind: SymbolKind::Local,
        });
        Some(ty)
    }

    fn resolve_expression(
        &mut self,
        expression: &Expr,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        self.resolve_expected(expression, None, body, scope)
    }

    fn resolve_expected(
        &mut self,
        expression: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let ty = self.resolve_expression_type(expression, expected, body, scope);
        self.record_callable_value(expression, ty.as_ref());
        if let Some(key) = inherent_owner(ty.as_ref()) {
            let specialized_fields = match &ty {
                Some(Type::Struct(shape)) if !shape.arguments.is_empty() => {
                    let mutable = scope.resolver.mutable_fields(key).expect("record fields");
                    let builder = scope.resolver.function(BodyKey::Item(key));
                    Some(
                        builder
                            .parameters
                            .iter()
                            .zip(mutable)
                            .filter_map(|(field, mutable)| {
                                let name = field.label?;
                                let ty = shape.member_type(field.ty.as_ref())?;
                                Some(FieldSymbol {
                                    name,
                                    signature: field_signature(name, &ty, *mutable),
                                })
                            })
                            .collect(),
                    )
                }
                _ => None,
            };
            self.record_expressions
                .push(super::model::RecordExpression {
                    offset: expression_span(expression).end,
                    key,
                    specialized_fields,
                });
        }
        ty
    }

    fn record_callable_value(&mut self, expression: &Expr, ty: Option<&Type>) {
        if let Some(Type::Function(function)) = ty {
            self.callable_values.push(super::model::CallableValue {
                span: expression_span(expression),
                labels: function
                    .parameters
                    .iter()
                    .map(|parameter| parameter.label)
                    .collect(),
                mutable: function
                    .parameters
                    .iter()
                    .any(|parameter| parameter.mutable),
            });
        }
    }

    fn literal_default(&mut self, kind: LiteralDefault, span: &Range<usize>) -> Option<Name> {
        let default = self.core.literal_default(kind);
        if default.is_none() {
            self.report(
                Code::LangItem,
                format!("missing bundled lang item `{}`", kind.role().name()),
                span.clone(),
            );
        }
        default
    }

    fn default_number(
        &mut self,
        value: &Literal,
        fractional: bool,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let kind = if fractional {
            LiteralDefault::Fractional
        } else {
            LiteralDefault::Integer
        };
        let name = self.literal_default(kind, &value.span)?;
        let primitive = self.core.info(name.as_str())?.primitive;
        match crate::eval::check_default_number(primitive, &value.text) {
            Some(true) => Some(Type::Builtin(primitive)),
            Some(false) => {
                self.report(
                    Code::NumericLiteral,
                    format!("numeric literal is out of range for `{name}`"),
                    value.span.clone(),
                );
                None
            }
            None => self
                .resolve_default_numeric_literal(name, primitive, value, fractional, body, scope),
        }
    }

    fn string(&mut self, value: &Literal) -> Option<Type> {
        self.check_literal_token(value)?;
        Some(Type::Builtin(Primitive::String))
    }

    /// Decode a literal token and report its first problem at the exact range.
    pub(super) fn check_literal_token(
        &mut self,
        value: &Literal,
    ) -> Option<super::literals::Decoded> {
        match super::literals::decode(value.text.as_str()) {
            Ok(decoded) => Some(decoded),
            Err(error) => {
                self.report(
                    error.code,
                    error.message,
                    value.span.start + error.range.start..value.span.start + error.range.end,
                );
                None
            }
        }
    }

    fn apply_pipeline_stage(
        &mut self,
        stage: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
        span: &Range<usize>,
    ) -> Option<Type> {
        match stage {
            Expr::Call {
                span: call_span,
                callee,
                type_arguments,
                arguments,
            } if matches!(callee.as_deref(), Some(Expr::Name(_))) => {
                let mut inserted = Vec::with_capacity(arguments.len() + 1);
                inserted.push(inserted_topic_argument(call_span));
                inserted.extend_from_slice(arguments);
                let call = Expr::Call {
                    span: call_span.clone(),
                    callee: callee.clone(),
                    type_arguments: type_arguments.clone(),
                    arguments: inserted,
                };
                self.resolve_expected(&call, expected, body, scope)
            }
            Expr::Name(name) => {
                let call = Expr::Call {
                    span: name.span.clone(),
                    callee: Some(Box::new(stage.clone())),
                    type_arguments: None,
                    arguments: vec![inserted_topic_argument(&name.span)],
                };
                self.resolve_expected(&call, expected, body, scope)
            }
            stage if grouped_callable_stage(stage) => {
                let call = Expr::Call {
                    span: span.clone(),
                    callee: Some(Box::new(stage.clone())),
                    type_arguments: None,
                    arguments: vec![inserted_topic_argument(span)],
                };
                self.resolve_expected(&call, expected, body, scope)
            }
            Expr::Lambda {
                parameters,
                body: block,
                ..
            } => self.resolve_pipeline_lambda(parameters, block, expected, body, scope),
            Expr::Block(block) if !block.is_interpolation() => {
                self.resolve_pipeline_lambda(&[], block, expected, body, scope)
            }

            _ => {
                self.report(
                    Code::PipelineStage,
                    "this pipeline stage cannot accept the inserted value".into(),
                    span.clone(),
                );
                None
            }
        }
    }

    fn resolve_pipeline_lambda(
        &mut self,
        parameters: &[ast::Parameter],
        block: &Block,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let input = scope.pipe?.clone()?;
        let callable = Type::function(
            vec![FunctionParam {
                mutable: false,
                label: None,
                binding: None,
                ty: input,
                has_default: false,
            }],
            expected.cloned().unwrap_or(Type::Hole),
            EffectSet::default(),
        );
        let Type::Function(result) = self.resolve_lambda(
            parameters,
            block,
            Some(&callable),
            body,
            scope,
            LambdaInvocation::default(),
        )?
        else {
            return None;
        };
        Some(result.return_type.clone())
    }

    fn resolve_composition(
        &mut self,
        left: &Expr,
        stage: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
        span: &Range<usize>,
    ) -> Option<Type> {
        let left_expected = if matches!(left, Expr::Lambda { .. })
            || matches!(left, Expr::Block(block) if !implicit_indices_in_block(block).is_empty())
        {
            match expected {
                Some(Type::Function(function)) => Some(Type::function(
                    function.parameters.clone(),
                    Type::Hole,
                    EffectSet::default(),
                )),
                _ => None,
            }
        } else {
            None
        };
        let left_ty = self.resolve_expected(left, left_expected.as_ref(), body, scope);
        let Some(Type::Function(left_fn)) = left_ty else {
            self.report(
                Code::CompositionStage,
                "the left-hand side of `>>` must be a callable".into(),
                expression_span(left),
            );
            return None;
        };
        let inferred = Type::Hole;
        let stage_expected = compose_adapter_expected(
            &left_fn,
            expected.or_else(|| {
                (matches!(stage, Expr::Lambda { .. })
                    || matches!(stage, Expr::Block(block) if !implicit_indices_in_block(block).is_empty()))
                .then_some(&inferred)
            }),
        );
        let stage_ty = if let Expr::Block(block) = stage
            && grouped_callable_stage(stage)
        {
            let ty = self.resolve_block(block, body, scope, stage_expected.as_ref());
            self.record_callable_value(stage, ty.as_ref());
            ty
        } else {
            self.resolve_expected(stage, stage_expected.as_ref(), body, scope)
        };
        let Some(Type::Function(right_fn)) = stage_ty else {
            self.report(
                Code::CompositionStage,
                "this composition stage cannot accept the previous result".into(),
                span.clone(),
            );
            return None;
        };
        if let Some(message) = composition_mismatch(&left_fn, &right_fn) {
            self.report(Code::CompositionStage, message, span.clone());
            return None;
        }
        let mut effects = left_fn.effects.clone();
        effects.merge(&right_fn.effects);
        Some(Type::function(
            left_fn.parameters.clone(),
            right_fn.return_type.clone(),
            effects,
        ))
    }

    fn resolve_expression_type(
        &mut self,
        expression: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if let Expr::Call {
            span,
            callee,
            arguments,
            ..
        } = expression
            && self.hooked_expression.as_ref() != Some(span)
        {
            if interpolation::is_hole(callee.as_deref(), arguments) {
                return self.resolve_interpolation_hole(
                    expression, span, arguments, expected, body, scope,
                );
            }
            if interpolation::concat_operands(expression) >= 3 {
                return self.resolve_concat_chain(expression, span, expected, body, scope);
            }
        }
        if let Expr::Block(block) = expression
            && self.hooked_expression.as_ref() != Some(&block.span)
            && interpolation::typed_target(block).is_some()
        {
            return self.resolve_interpolation_target(expression, block, expected, body, scope);
        }
        let function = body.function;
        match expression {
            Expr::DefaultArgument(_) => None,
            Expr::Compose { left, stage, span } => {
                self.resolve_composition(left, stage, expected, body, scope, span)
            }
            Expr::Pipeline { left, stage, span } => {
                let input = self.resolve_expression(left, body, scope);
                let stage_scope = Scope {
                    pipe: Some(&input),
                    ..scope
                };
                let result = if stage_uses_topic(stage) {
                    self.resolve_expected(stage, expected, body, stage_scope)
                } else {
                    self.apply_pipeline_stage(stage, expected, body, stage_scope, span)
                };
                if input == Some(Type::Builtin(Primitive::Never)) {
                    input
                } else {
                    result
                }
            }
            Expr::Integer(value) => self.default_number(value, false, body, scope),
            Expr::Float(value) => self.default_number(value, true, body, scope),
            Expr::TypedLiteral {
                target,
                type_arguments,
                arguments,
                span,
            } => self.resolve_typed_literal(
                target,
                type_arguments.as_deref(),
                arguments,
                span,
                body,
                scope,
            ),
            Expr::String(value) => self.resolve_text_literal(value, body, scope),
            Expr::InterpolationText {
                literal,
                holes,
                first,
                ..
            } => {
                if *first
                    && let Err(error) =
                        super::literals::interpolation_parts(literal.text.as_str(), holes)
                {
                    let start = literal.span.start;
                    self.report(
                        error.code,
                        error.message,
                        start + error.range.start..start + error.range.end,
                    );
                }
                Some(Type::Builtin(Primitive::String))
            }
            Expr::Char(value) => self.resolve_char_literal(value, body, scope),
            Expr::Bytes(value) => self.resolve_bytes_literal(value, body, scope),
            Expr::Byte(value) => self.resolve_byte_literal(value),
            Expr::TypedText {
                span,
                target,
                value,
            } => self.resolve_prefixed_text(target, value, span, body, scope),
            Expr::Collection { .. } => self.collection(expression, expected, body, scope),
            Expr::Boolean(_) => Some(Type::Builtin(Primitive::Bool)),
            Expr::Unit(_) => Some(Type::Builtin(Primitive::Unit)),
            Expr::Field { base, name, .. } => {
                let ty = self.resolve_expression(base, body, scope);
                self.record_member_methods(base, ty.as_ref(), body, scope);
                if self.has_field(ty.as_ref(), name, scope) {
                    let ty = self.resolve_field(ty, name, scope).0;
                    return self.refined_type(expression, body, scope).or(ty);
                }
                if let Some(key) = method_owner(ty.as_ref()) {
                    let methods = scope.resolver.inherent_methods(key, name.text);
                    if !methods.is_empty() {
                        return self.method_value(name, &methods, expected, body, scope);
                    }
                }
                self.resolve_field(ty, name, scope).0
            }
            Expr::Jump { .. } => self.resolve_jump(expression, body, scope),
            Expr::Borrow { target, .. } => self.resolve_borrow(target, body, scope),
            Expr::Match {
                span,
                scrutinee,
                arms,
            } => self.resolve_match(span, scrutinee, arms, expected, body, scope),
            Expr::If { .. } => {
                self.resolve_conditional(expression, expected, body, scope)
                    .0
            }
            Expr::VariantShorthand { .. } => {
                self.resolve_variant_shorthand(expression, expected, body, scope)
            }
            Expr::Construct { span, arguments } => {
                let (contextual, argument_types) =
                    self.prepare_arguments(arguments, body, scope, false);
                let Some(owner) = function.owner.filter(|_| body.initializer_body) else {
                    self.report(
                        Code::InvalidFieldConstruction,
                        "Self field construction is available inside an initializer body".into(),
                        span.clone(),
                    );
                    return None;
                };
                let callee = Text {
                    text: Name::new("Self"),
                    span: span.start..span.start + 4,
                };
                self.resolve_candidates(
                    CallSite {
                        callee: &callee,
                        span,
                        arguments,
                        argument_types: &argument_types,
                        contextual,
                        explicit_types: None,
                    },
                    body,
                    scope,
                    &[BodyKey::Item(owner)],
                    CallKind::Ordinary,
                    &[],
                )
            }
            Expr::Block(block) => {
                if matches!(expected, Some(Type::Function(_))) && !block.is_interpolation() {
                    self.resolve_lambda(
                        &[],
                        block,
                        expected,
                        body,
                        scope,
                        LambdaInvocation::default(),
                    )
                } else if !implicit_indices_in_block(block).is_empty() {
                    self.report(
                        Code::UntypedLambda,
                        "this lambda needs an expected function type".into(),
                        block.span.clone(),
                    );
                    None
                } else {
                    self.resolve_block(block, body, scope, expected)
                }
            }
            Expr::Lambda {
                annotations,
                parameters,
                body: lambda_body,
                span,
            } => {
                if !annotations.is_empty() {
                    scope
                        .resolver
                        .check_attributes(self, annotations, AttributeTarget::Lambda);
                }
                for parameter in parameters {
                    if !parameter.annotations.is_empty() {
                        scope.resolver.check_attributes(
                            self,
                            &parameter.annotations,
                            AttributeTarget::Parameter,
                        );
                    }
                }
                if matches!(expected, Some(Type::Function(_))) {
                    self.resolve_lambda(
                        parameters,
                        lambda_body,
                        expected,
                        body,
                        scope,
                        LambdaInvocation::default(),
                    )
                } else {
                    self.report(
                        Code::UntypedLambda,
                        "this lambda needs an expected function type".into(),
                        span.clone(),
                    );
                    None
                }
            }
            Expr::Dollar { span, kind } => self.resolve_dollar(*kind, span.clone(), body, scope),
            Expr::Name(name) => {
                self.check_var_capture(name, body);
                if let Some(Type::EntityRef(super::ReferenceKind::Requirement, _)) = expected
                    && let Some(key) = scope.resolver.requirement_reference(name.text)
                {
                    self.references.push(Reference {
                        span: name.span.clone(),
                        target: key,
                        kind: SymbolKind::Requirement,
                    });
                    return expected.cloned();
                }
                if let Some(ty) = self.resolve_local(name) {
                    return self.refined_type(expression, body, scope).or(ty);
                }
                if let Some(parameter) = function.bindings.get(&name.text) {
                    let Some(parameter) = parameter else {
                        return None;
                    };
                    if *parameter >= body.parameters {
                        self.report(
                            Code::DefaultParameterScope,
                            format!(
                                "default cannot refer to parameter `{}` before it is bound",
                                name.text
                            ),
                            name.span.clone(),
                        );
                        return None;
                    }
                    let parameter = &function.parameters[*parameter];
                    if let Some(id) = parameter.binding_id {
                        self.references.push(Reference {
                            span: name.span.clone(),
                            target: id,
                            kind: SymbolKind::Parameter,
                        });
                    }
                    return self
                        .refined_type(expression, body, scope)
                        .or_else(|| parameter.ty.clone());
                }
                if let Some((id, ty)) = scope.resolver.constant(name.text).or_else(|| {
                    name.text
                        .as_str()
                        .contains("::")
                        .then(|| scope.resolver.pattern_constant(name.text))
                        .flatten()
                }) {
                    if !body.pure
                        && function.phase == ast::CallablePhase::Runtime
                        && !function.comptime
                        && !function.key().is_some_and(|key| key.attribute)
                        && let Some(Ok(value)) =
                            scope.resolver.evaluate_literal(crate::eval::Expression {
                                span: name.span.clone(),
                                kind: crate::eval::Kind::Extension(
                                    crate::eval::CompilerKind::Local(name.text, Some(*id)),
                                ),
                            })
                        && let Some(member) = value.non_materializable_member()
                    {
                        self.report(
                            Code::NonconstantInitializer,
                            format!(
                                "constant member `{}{member}` cannot be materialized at runtime",
                                name.text
                            ),
                            name.span.clone(),
                        );
                    }
                    self.references.push(Reference {
                        span: name.span.clone(),
                        target: *id,
                        kind: SymbolKind::Constant,
                    });
                    return ty.clone();
                }
                if let Some(indices) = scope.resolver.name(name.text) {
                    if let [key] = indices.as_ref() {
                        self.use_function(body, *key);
                        let function = scope.resolver.function(*key);
                        self.references.push(Reference {
                            span: name.span.clone(),
                            target: function.definition,
                            kind: SymbolKind::Function,
                        });
                        return Some(declared_function_type(function, scope.resolver));
                    }
                    if let Some(wanted @ Type::Function(_)) = expected {
                        let matches: Vec<_> = indices
                            .iter()
                            .copied()
                            .filter_map(|key| {
                                let ty = declared_function_type(
                                    scope.resolver.function(key),
                                    scope.resolver,
                                );
                                (ty.inhabits(wanted) || ty.throws_beyond(wanted).is_some())
                                    .then_some((key, ty))
                            })
                            .collect();
                        match matches.as_slice() {
                            [(key, ty)] => {
                                self.use_function(body, *key);
                                self.references.push(Reference {
                                    span: name.span.clone(),
                                    target: scope.resolver.function(*key).definition,
                                    kind: SymbolKind::Function,
                                });
                                return Some(ty.clone());
                            }
                            [] => {
                                self.report(
                                    Code::NoMatch,
                                    format!(
                                        "no overload of `{}` matches the expected function type",
                                        name.text
                                    ),
                                    name.span.clone(),
                                );
                            }
                            _ => {
                                self.report(
                                    Code::AmbiguousCall,
                                    format!(
                                        "`{}` is ambiguous between {} overloads",
                                        name.text,
                                        matches.len()
                                    ),
                                    name.span.clone(),
                                );
                            }
                        }
                    } else {
                        for &key in indices.iter() {
                            self.use_function(body, key);
                        }
                    }
                } else if let Some(result) = self.resolve_variant_name(name, expected, scope) {
                    return result;
                } else {
                    self.diagnostics.push(
                        Code::UnknownName
                            .diagnostic(format!("unknown name `{}`", name.text), name.span.clone()),
                    );
                }
                None
            }
            Expr::Call {
                span,
                callee,
                type_arguments,
                arguments,
            }
            | Expr::PartialApply {
                span,
                callee,
                type_arguments,
                arguments,
            } => {
                if scope.resolver.in_derive()
                    && let Some(Expr::Name(name)) = callee.as_deref()
                    && let Some(result) = self.reflected_projection(name, arguments, body, scope)
                {
                    return result;
                }
                let (contextual, mut argument_types) = callee
                    .as_deref()
                    .and_then(|callee| {
                        self.reflection_type_argument(callee, arguments, body, scope)
                    })
                    .map_or_else(
                        || {
                            let contextual = self.defers_call_argument(
                                callee.as_deref(),
                                arguments,
                                body,
                                scope,
                            );
                            self.prepare_arguments(arguments, body, scope, contextual)
                        },
                        |ty| (false, vec![Some(ty)]),
                    );
                if !contextual
                    && let Some(Expr::Name(name)) = callee.as_deref()
                    && let Some(family) = scope.resolver.family(name.text)
                    && let [key] = family.as_ref()
                {
                    let target = scope.resolver.function(*key);
                    if let Some(slots) = argument_slots(arguments, target) {
                        for (index, argument) in arguments.iter().enumerate() {
                            if argument_types.get(index) != Some(&None) {
                                continue;
                            }
                            let Some(Expr::Name(argument_name)) = argument.value.as_ref() else {
                                continue;
                            };
                            let Some(overloads) = scope.resolver.name(argument_name.text) else {
                                continue;
                            };
                            if overloads.len() < 2 {
                                continue;
                            }
                            let expected = target.parameters[slots[index]]
                                .ty
                                .as_ref()
                                .map(|ty| ty.partially_substitute(&[]));
                            argument_types[index] = self.resolve_expected(
                                argument.value.as_ref().unwrap(),
                                expected.as_ref(),
                                body,
                                scope,
                            );
                        }
                    }
                }
                let explicit = if let Some(types) = type_arguments {
                    let resolved: Vec<_> = types
                        .iter()
                        .map(|ty| {
                            self.resolve_type(
                                ty,
                                &function.type_parameters,
                                function.type_parameter_owner(),
                                scope.resolver,
                            )
                        })
                        .collect();
                    Some(resolved.into_iter().collect::<Option<Vec<_>>>()?)
                } else {
                    None
                };
                let callee = callee.as_deref()?;
                if let Expr::Field { base, name, .. } = callee {
                    return self.call_inherent_method(
                        CallSite {
                            callee: name,
                            span,
                            arguments,
                            argument_types: &argument_types,
                            contextual,
                            explicit_types: explicit.as_deref(),
                        },
                        base,
                        body,
                        scope,
                    );
                }
                let Expr::Name(callee) = callee else {
                    let ty = self.resolve_expression(callee, body, scope);
                    let name = Text {
                        text: Name::new("<callable>"),
                        span: expression_span(callee),
                    };
                    return self.call_function_value(
                        CallSite {
                            callee: &name,
                            span,
                            arguments,
                            argument_types: &argument_types,
                            contextual,
                            explicit_types: explicit.as_deref(),
                        },
                        body,
                        scope,
                        ty.as_ref(),
                        "expression",
                    );
                };
                self.select_overload(
                    CallSite {
                        callee,
                        span,
                        arguments,
                        argument_types: &argument_types,
                        contextual,
                        explicit_types: explicit.as_deref(),
                    },
                    expected,
                    body,
                    scope,
                )
            }
        }
    }

    fn call_function_value(
        &mut self,
        call: CallSite<'_>,
        mut body: Body<'_>,
        scope: Scope<'_>,
        ty: Option<&Type>,
        kind: &str,
    ) -> Option<Type> {
        let callee = call.callee;
        let Type::Function(function) = ty? else {
            self.diagnostics.push(Code::NotCallable.diagnostic(
                format!("`{}` is a {kind}, not a function", callee.text),
                callee.span.clone(),
            ));
            return None;
        };
        if let Some((code, message)) = pipeline_insertion_error(
            call.arguments,
            function
                .parameters
                .first()
                .map(|parameter| (parameter.label, parameter.mutable)),
        ) {
            self.report(code, message, callee.span.clone());
            return None;
        }
        let Some(slots) = function_value_slots(call.arguments, function) else {
            let required = function
                .parameters
                .iter()
                .filter(|parameter| !parameter.has_default)
                .count();
            let code = if call.arguments.len() > function.parameters.len()
                || call.arguments.len() < required
            {
                Code::ArgumentCount
            } else {
                Code::ArgumentLabel
            };
            self.diagnostics.push(code.diagnostic(
                if code == Code::ArgumentCount {
                    argument_count_message(function.parameters.len(), call.arguments.len())
                } else {
                    "arguments do not match the parameter labels and required slots".into()
                },
                call.span.clone(),
            ));
            return None;
        };
        self.callable_applications
            .push(super::model::CallableApplication {
                span: call.span.clone(),
                target: None,
                slots: slots.clone(),
                parameter_count: function.parameters.len(),
                mutable: function
                    .parameters
                    .iter()
                    .any(|parameter| parameter.mutable),
                receiver: false,
            });
        self.check_call_places(
            call,
            &slots,
            |slot| {
                let parameter = &function.parameters[slot];
                mutation::Slot {
                    label: parameter.label,
                    mutable: parameter.mutable,
                    ty: Some(parameter.ty.clone()),
                }
            },
            body,
            scope,
        );
        let partial = call.arguments.iter().any(Argument::is_partial_hole);
        let mut bound_diverges = false;

        for (index, argument) in call.arguments.iter().enumerate() {
            if argument.is_partial_hole() {
                continue;
            }
            let parameter = &function.parameters[slots[index]];
            match (
                parameter.label,
                argument.label.as_ref().map(|label| label.text),
            ) {
                (Some(expected), Some(actual)) if expected == actual => {}
                (Some(expected), Some(actual)) => {
                    self.diagnostics.push(
                        Code::ArgumentLabel.diagnostic(
                            format!(
                                "expected label `{expected}` for argument {}, found `{actual}`",
                                index + 1
                            ),
                            argument
                                .label
                                .as_ref()
                                .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                        ),
                    );
                }
                (Some(expected), None) => {
                    self.diagnostics.push(Code::ArgumentLabel.diagnostic(
                        format!("expected label `{expected}` for argument {}", index + 1),
                        argument.span.clone(),
                    ));
                }
                (None, Some(_)) => {
                    self.diagnostics.push(
                        Code::ArgumentLabel.diagnostic(
                            format!("argument {} is positional", index + 1),
                            argument
                                .label
                                .as_ref()
                                .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                        ),
                    );
                }
                (None, None) => {}
            }
            let actual = if call.contextual {
                argument.value.as_ref().and_then(|value| {
                    self.resolve_argument(
                        value,
                        Some(&parameter.ty),
                        body,
                        scope,
                        LambdaInvocation {
                            in_place: !partial
                                && function.contracts.invocation(slots[index]).is_some(),
                            ..LambdaInvocation::default()
                        },
                    )
                })
            } else {
                call.argument_types.get(index).cloned().flatten()
            };
            if let Some(actual) = actual.as_ref() {
                let expected = &parameter.ty;
                if let Some(errors) = actual.throws_beyond(expected) {
                    for error in errors {
                        self.report(
                            Code::EscapingError,
                            escaping_function_message(&error, expected),
                            argument
                                .value
                                .as_ref()
                                .map_or_else(|| argument.span.clone(), expression_span),
                        );
                    }
                } else if !scope.accepts(actual, expected, body.function) {
                    self.report(
                        Code::ArgumentType,
                        format!("expected `{expected}`, found `{actual}`"),
                        argument
                            .value
                            .as_ref()
                            .map_or_else(|| argument.span.clone(), expression_span),
                    );
                }
            }
            if actual.as_ref().is_some_and(Type::is_never) {
                bound_diverges = true;
                body.unreachable = true;
            }
        }
        if partial {
            if bound_diverges {
                return Some(Type::Builtin(Primitive::Never));
            }
            return Some(partial_function_value(
                function,
                call.arguments,
                call.argument_types,
                &slots,
            ));
        }
        if !body.unreachable {
            self.effects.push(super::effects::Effect {
                caller: (!body.pure).then_some(body.function.body),
                target: super::effects::CallTarget {
                    id: body.function.body,
                    substitutions: Vec::new(),
                    value_errors: Some(function.effects.clone()),
                    effect_arguments: Vec::new(),
                    handles_errors: false,
                },
                span: call.span.clone(),
                delegation: false,
            });
        }
        if !function.contracts.is_empty() {
            self.record_implications(
                call.span,
                call.arguments,
                &slots,
                &function.contracts,
                body,
                scope,
            );
        }
        Some(function.return_type.clone())
    }

    fn record_enum_completion(&mut self, offset: usize, shape: &records::EnumShape) {
        self.enum_shorthands.push((offset, shape.key));
        self.enum_variants
            .entry(shape.key)
            .or_insert_with(|| enum_variant_symbols(shape));
    }

    fn resolve_variant_shorthand(
        &mut self,
        expression: &Expr,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        let Expr::VariantShorthand {
            span,
            name,
            type_arguments,
            arguments,
        } = expression
        else {
            return None;
        };
        // Bare `.` while typing — keep any known enum for completion and stop.
        if name.text.as_str().is_empty() {
            if let Some(Type::Enum(enumeration)) = expected
                && let Some(shape) = scope.resolver.enum_shape(enumeration.key)
            {
                self.record_enum_completion(span.start, &shape);
            }
            return None;
        }
        let enumeration = match expected {
            Some(Type::Enum(enumeration)) => enumeration.clone(),
            Some(Type::Function(wanted)) => match &wanted.return_type {
                Type::Enum(enumeration) => enumeration.clone(),
                Type::Hole => {
                    let shape = self.lang_enum_for_variant(name.text.as_str(), span, scope)?;
                    Arc::new(NominalType {
                        key: shape.key,
                        arity: shape.arity,
                        arguments: Arc::from(
                            std::iter::repeat_n(Type::Hole, shape.arity).collect::<Vec<_>>(),
                        ),
                    })
                }
                _ => {
                    self.report(
                        Code::CannotInferVariant,
                        format!(
                            "cannot infer the variant `.{}` without an expected enum type",
                            name.text
                        ),
                        span.clone(),
                    );
                    return None;
                }
            },
            Some(Type::Hole) => {
                let shape = self.lang_enum_for_variant(name.text.as_str(), span, scope)?;
                Arc::new(NominalType {
                    key: shape.key,
                    arity: shape.arity,
                    arguments: Arc::from(
                        std::iter::repeat_n(Type::Hole, shape.arity).collect::<Vec<_>>(),
                    ),
                })
            }
            _ => {
                self.report(
                    Code::CannotInferVariant,
                    format!(
                        "cannot infer the variant `.{}` without an expected type",
                        name.text
                    ),
                    span.clone(),
                );
                return None;
            }
        };
        let shape = scope.resolver.enum_shape(enumeration.key)?;
        self.record_enum_completion(span.start, &shape);
        let Some(variant) = shape
            .variants
            .iter()
            .find(|variant| {
                variant
                    .name
                    .is_some_and(|variant_name| variant_name == name.text)
            })
            .cloned()
        else {
            self.report(
                Code::UnknownVariant,
                format!("unknown variant `{}`", name.text),
                name.span.clone(),
            );
            return None;
        };
        let qualified = format!("{}::{}", enumeration.key.name, name.text);
        let callee = Text {
            text: Name::new(&qualified),
            span: name.span.clone(),
        };
        let enum_expected = Type::Enum(enumeration);
        let value_expected = match expected {
            Some(Type::Function(_)) => expected,
            _ => Some(&enum_expected),
        };
        let explicit = if let Some(types) = type_arguments {
            let resolved: Vec<_> = types
                .iter()
                .map(|ty| {
                    self.resolve_type(
                        ty,
                        &body.function.type_parameters,
                        body.function.type_parameter_owner(),
                        scope.resolver,
                    )
                })
                .collect();
            Some(resolved.into_iter().collect::<Option<Vec<_>>>()?)
        } else {
            None
        };
        match arguments {
            None => self.resolve_found_variant_name(&callee, shape, &variant, value_expected),
            Some(arguments) => {
                let (contextual, argument_types) =
                    self.prepare_arguments(arguments, body, scope, false);
                self.resolve_found_variant_call(
                    CallSite {
                        callee: &callee,
                        span,
                        arguments,
                        argument_types: &argument_types,
                        contextual,
                        explicit_types: explicit.as_deref(),
                    },
                    shape,
                    &variant,
                    Some(&enum_expected),
                )
            }
        }
    }

    /// When a leading-dot variant has no enum expected type (a hole, such as an unbound
    /// callback return), try the bundled `Option` and `Result` enums by variant name.
    fn lang_enum_for_variant(
        &mut self,
        variant: &str,
        span: &Range<usize>,
        scope: Scope<'_>,
    ) -> Option<records::EnumShape> {
        for role in [LangItem::Option, LangItem::Result] {
            let Some(Type::Enum(shape)) = scope.resolver.lang_type(role) else {
                continue;
            };
            let Some(enum_shape) = scope.resolver.enum_shape(shape.key) else {
                continue;
            };
            if enum_shape
                .variants
                .iter()
                .any(|candidate| candidate.name.is_some_and(|name| name.as_str() == variant))
            {
                return Some(enum_shape);
            }
        }
        self.report(
            Code::CannotInferVariant,
            format!("cannot infer the variant `.{variant}` without an expected type"),
            span.clone(),
        );
        None
    }

    fn resolve_variant_name(
        &mut self,
        name: &Text,
        expected: Option<&Type>,
        scope: Scope<'_>,
    ) -> Option<Option<Type>> {
        let found = self.lookup_variant(name.text.as_str(), name.span.clone(), scope)?;
        let Some((shape, variant)) = found else {
            return Some(None);
        };
        Some(self.resolve_found_variant_name(name, shape, &variant, expected))
    }

    fn resolve_found_variant_name(
        &mut self,
        name: &Text,
        shape: records::EnumShape,
        variant: &records::VariantShape,
        expected: Option<&Type>,
    ) -> Option<Type> {
        if let Some(Type::Function(wanted)) = expected
            && !matches!(variant.payload, records::VariantShapePayload::Unit)
        {
            return self.variant_as_function(name, shape, variant, wanted);
        }
        if !matches!(variant.payload, records::VariantShapePayload::Unit) {
            // Without an expected function type, leave the argument unresolved so a
            // later contextual pass (as for overloaded names) can supply one.
            expected?;
            self.report(
                Code::NoMatch,
                format!(
                    "variant `{}` requires a payload",
                    variant
                        .name
                        .map_or_else(|| "?".to_owned(), |name| name.to_string())
                ),
                name.span.clone(),
            );
            return None;
        }
        let substitutions = match variant_substitutions(&shape, expected, None) {
            Ok(substitutions) => substitutions,
            Err(actual) => {
                self.report_type_argument_count(shape.arity, actual, name.span.clone());
                return None;
            }
        };
        self.finish_variant(name.span.clone(), shape, variant, substitutions)
    }

    /// A payload variant used where a matching function type is expected becomes a
    /// constructor function, such as `Option::Some` as `fn(_ value: T) -> Option<T>`.
    fn variant_as_function(
        &mut self,
        name: &Text,
        shape: records::EnumShape,
        variant: &records::VariantShape,
        wanted: &super::types::FunctionType,
    ) -> Option<Type> {
        let variant_name = variant
            .name
            .map_or_else(|| "?".to_owned(), |name| name.to_string());
        let mut substitutions = match variant_substitutions(
            &shape,
            (!matches!(wanted.return_type, Type::Hole)).then_some(&wanted.return_type),
            None,
        ) {
            Ok(substitutions) => substitutions,
            Err(actual) => {
                self.report_type_argument_count(shape.arity, actual, name.span.clone());
                return None;
            }
        };
        let parameters = match &variant.payload {
            records::VariantShapePayload::Unit => unreachable!("checked by caller"),
            records::VariantShapePayload::Positional(payload) => {
                if wanted.parameters.len() != 1 {
                    self.report(
                        Code::NoMatch,
                        format!(
                            "variant `{variant_name}` takes one positional payload, found {} parameters",
                            wanted.parameters.len()
                        ),
                        name.span.clone(),
                    );
                    return None;
                }
                if wanted.parameters[0].label.is_some() {
                    self.report(
                        Code::UnlabeledField,
                        format!("variant `{variant_name}` takes a positional payload"),
                        name.span.clone(),
                    );
                    return None;
                }
                if let Some(payload) = payload.as_ref()
                    && !matches!(wanted.parameters[0].ty, Type::Hole)
                    && let Err((expected_ty, actual)) =
                        bind_type(payload, &wanted.parameters[0].ty, &mut substitutions)
                {
                    self.report(
                        Code::ArgumentType,
                        format!("expected `{expected_ty}`, found `{actual}`"),
                        name.span.clone(),
                    );
                    return None;
                }
                let ty = payload
                    .as_ref()
                    .and_then(|ty| ty.substitute(&substitutions))
                    .unwrap_or_else(|| wanted.parameters[0].ty.clone());
                vec![FunctionParam {
                    mutable: false,
                    label: None,
                    binding: wanted.parameters[0].binding,
                    ty,
                    has_default: false,
                }]
            }
            records::VariantShapePayload::Named(fields) => {
                if wanted.parameters.len() != fields.len() {
                    self.report(
                        Code::NoMatch,
                        argument_count_message(fields.len(), wanted.parameters.len()),
                        name.span.clone(),
                    );
                    return None;
                }
                let mut parameters = Vec::with_capacity(fields.len());
                for (parameter, (field_name, field_ty)) in wanted.parameters.iter().zip(fields) {
                    if parameter.label != *field_name {
                        let expected =
                            field_name.map_or_else(|| "_".into(), |name| name.to_string());
                        let found = parameter
                            .label
                            .map_or_else(|| "_".into(), |name| name.to_string());
                        self.report(
                            Code::ArgumentLabel,
                            format!(
                                "variant `{variant_name}` expects label `{expected}`, found `{found}`"
                            ),
                            name.span.clone(),
                        );
                        return None;
                    }
                    if let Some(field_ty) = field_ty.as_ref()
                        && !matches!(parameter.ty, Type::Hole)
                        && let Err((expected_ty, actual)) =
                            bind_type(field_ty, &parameter.ty, &mut substitutions)
                    {
                        self.report(
                            Code::ArgumentType,
                            format!("expected `{expected_ty}`, found `{actual}`"),
                            name.span.clone(),
                        );
                        return None;
                    }
                    let ty = field_ty
                        .as_ref()
                        .and_then(|ty| ty.substitute(&substitutions))
                        .unwrap_or_else(|| parameter.ty.clone());
                    parameters.push(FunctionParam {
                        mutable: false,
                        label: parameter.label,
                        binding: parameter.binding,
                        ty,
                        has_default: false,
                    });
                }
                parameters
            }
        };
        // Unbound enum type parameters become holes in the constructor's return type
        // (`Result::Ok` as `function(_ value: T) -> Result<T, ?>`) so a surrounding
        // expected function type can still fill them.
        let substitutions: Vec<_> = substitutions
            .into_iter()
            .map(|ty| Some(ty.unwrap_or(Type::Hole)))
            .collect();
        let return_type = self.finish_variant(name.span.clone(), shape, variant, substitutions)?;
        Some(Type::function(
            parameters,
            return_type,
            EffectSet::default(),
        ))
    }

    fn resolve_variant_call(
        &mut self,
        call: CallSite<'_>,
        expected: Option<&Type>,
        scope: Scope<'_>,
    ) -> Option<Option<Type>> {
        let found =
            self.lookup_variant(call.callee.text.as_str(), call.callee.span.clone(), scope)?;
        let Some((shape, variant)) = found else {
            return Some(None);
        };
        Some(self.resolve_found_variant_call(call, shape, &variant, expected))
    }

    fn resolve_found_variant_call(
        &mut self,
        call: CallSite<'_>,
        shape: records::EnumShape,
        variant: &records::VariantShape,
        expected: Option<&Type>,
    ) -> Option<Type> {
        self.reject_borrows(call.arguments);
        let name = variant
            .name
            .map_or_else(|| "?".to_owned(), |name| name.to_string());
        let mut substitutions = match variant_substitutions(&shape, expected, call.explicit_types) {
            Ok(substitutions) => substitutions,
            Err(actual) => {
                self.report_type_argument_count(shape.arity, actual, call.span.clone());
                return None;
            }
        };
        // Expected enum types that still contain holes (unbound callback returns) may leave
        // other parameters open; keep those as holes instead of failing inference.
        let allow_holes = matches!(
            expected,
            Some(Type::Enum(enumeration))
                if enumeration.arguments.iter().any(|ty| matches!(ty, Type::Hole))
        );
        let finish = |this: &mut Self, substitutions: Vec<Option<Type>>| {
            let substitutions = if allow_holes {
                substitutions
                    .into_iter()
                    .map(|ty| Some(ty.unwrap_or(Type::Hole)))
                    .collect()
            } else {
                substitutions
            };
            this.finish_variant(call.callee.span.clone(), shape, variant, substitutions)
        };
        match &variant.payload {
            records::VariantShapePayload::Unit => {
                self.report(
                    Code::NoMatch,
                    format!("unit variant `{name}` takes no arguments"),
                    call.callee.span.clone(),
                );
                None
            }
            records::VariantShapePayload::Positional(payload) => {
                if call
                    .arguments
                    .iter()
                    .any(|argument| argument.label.is_some())
                {
                    self.report(
                        Code::UnlabeledField,
                        format!("variant `{name}` takes a positional payload"),
                        call.span.clone(),
                    );
                    return None;
                }
                if call.arguments.len() != 1 {
                    self.report(
                        Code::NoMatch,
                        argument_count_message(1, call.arguments.len()),
                        call.span.clone(),
                    );
                    return None;
                }
                if let (Some(payload), Some(actual)) = (
                    payload.as_ref(),
                    call.argument_types.first().and_then(Option::as_ref),
                ) && let Err((expected_ty, actual)) =
                    bind_type(payload, actual, &mut substitutions)
                {
                    self.report(
                        Code::ArgumentType,
                        format!("expected `{expected_ty}`, found `{actual}`"),
                        call.arguments[0]
                            .value
                            .as_ref()
                            .map_or_else(|| call.arguments[0].span.clone(), expression_span),
                    );
                    return None;
                }
                finish(self, substitutions)
            }
            records::VariantShapePayload::Named(fields) => {
                match named_variant_slots(call.arguments, fields) {
                    Err(error) => {
                        let (code, message, span) = error.diagnostic(call.span);
                        self.report(code, message, span);
                        None
                    }
                    Ok(slots) => {
                        for (index, &slot) in slots.iter().enumerate() {
                            let Some(expected_ty) = fields[slot].1.as_ref() else {
                                continue;
                            };
                            let Some(actual) =
                                call.argument_types.get(index).and_then(Option::as_ref)
                            else {
                                continue;
                            };
                            if let Err((expected_ty, actual)) =
                                bind_type(expected_ty, actual, &mut substitutions)
                            {
                                self.report(
                                    Code::ArgumentType,
                                    format!("expected `{expected_ty}`, found `{actual}`"),
                                    call.arguments[index].value.as_ref().map_or_else(
                                        || call.arguments[index].span.clone(),
                                        expression_span,
                                    ),
                                );
                                return None;
                            }
                        }
                        finish(self, substitutions)
                    }
                }
            }
        }
    }

    fn lookup_variant(
        &mut self,
        name: &str,
        span: Range<usize>,
        scope: Scope<'_>,
    ) -> Option<Option<(records::EnumShape, records::VariantShape)>> {
        let (owner_name, variant_name) = name.rsplit_once("::")?;
        let Type::Enum(enumeration) = scope.resolver.type_named(owner_name)? else {
            return None;
        };
        let shape = scope.resolver.enum_shape(enumeration.key)?;
        let variant = shape
            .variants
            .iter()
            .find(|variant| {
                variant
                    .name
                    .is_some_and(|name| name.as_str() == variant_name)
            })
            .cloned();
        let Some(variant) = variant else {
            if inherent_owner(scope.resolver.type_named(owner_name)).is_some_and(|key| {
                !scope
                    .resolver
                    .inherent_methods(MethodOwner::Item(key), Name::new(variant_name))
                    .is_empty()
            }) {
                return None;
            }
            self.report(
                Code::UnknownVariant,
                format!("unknown variant `{variant_name}`"),
                span,
            );
            return Some(None);
        };
        Some(Some((shape, variant)))
    }

    fn report_type_argument_count(&mut self, expected: usize, actual: usize, span: Range<usize>) {
        let noun = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        self.report(
            Code::TypeArgumentCount,
            format!("expected {expected} type {noun}, found {actual}"),
            span,
        );
    }

    fn finish_variant(
        &mut self,
        span: Range<usize>,
        shape: records::EnumShape,
        variant: &records::VariantShape,
        substitutions: Vec<Option<Type>>,
    ) -> Option<Type> {
        let variant_name = variant.name?;
        let variant_start = span.end.checked_sub(variant_name.as_str().len())?;
        if variant_start > span.start {
            let owner_end = variant_start.saturating_sub("::".len());
            if owner_end > span.start {
                self.references.push(Reference {
                    span: span.start..owner_end,
                    target: DefKey::Item(shape.key),
                    kind: SymbolKind::Enum,
                });
            }
        }
        self.references.push(Reference {
            span: variant_start..span.end,
            target: DefKey::Variant {
                owner: shape.key,
                name: variant_name,
            },
            kind: SymbolKind::Enum,
        });
        if let Some(name) = substitutions
            .iter()
            .zip(&shape.type_parameters)
            .find_map(|(ty, name)| ty.is_none().then_some(*name))
        {
            self.report(
                Code::CannotInferTypeArgument,
                format!(
                    "cannot infer `{name}` from the arguments. Supply an explicit type argument"
                ),
                span,
            );
            return None;
        }
        let arguments = substitutions.into_iter().flatten().collect::<Arc<[_]>>();
        Some(Type::Enum(Arc::new(NominalType {
            key: shape.key,
            arity: shape.arity,
            arguments,
        })))
    }

    fn select_overload(
        &mut self,
        call: CallSite<'_>,
        expected: Option<&Type>,
        body: Body<'_>,
        scope: Scope<'_>,
    ) -> Option<Type> {
        if let Some(result) = self.resolve_variant_call(call, expected, scope) {
            return result;
        }
        let callee = call.callee;
        let function = body.function;
        self.check_var_capture(callee, body);
        if let Some(ty) = self.resolve_local(callee) {
            return self.call_function_value(call, body, scope, ty.as_ref(), "local binding");
        }
        if call.arguments.is_empty()
            && call.explicit_types.is_none_or(|types| types.is_empty())
            && let Some(key) = scope.resolver.requirement_reference(callee.text)
            && let DefKey::Item(item) = key
        {
            let has_function = scope
                .resolver
                .family(callee.text)
                .is_some_and(|family| !family.is_empty());
            if has_function {
                self.report(
                    Code::AmbiguousCall,
                    format!("`{}` names both a function and a requirement", callee.text),
                    callee.span.clone(),
                );
                return None;
            }
            self.references.push(Reference {
                span: callee.span.clone(),
                target: key,
                kind: SymbolKind::Requirement,
            });
            self.requirement_uses.push((body.function.body, item));
            return Some(
                scope
                    .resolver
                    .requirement_type(item)
                    .cloned()
                    .unwrap_or(Type::Hole),
            );
        }
        if let Some(parameter) = function.bindings.get(&callee.text) {
            let Some(parameter) = parameter else {
                return None;
            };
            if *parameter >= body.parameters {
                self.report(
                    Code::DefaultParameterScope,
                    format!(
                        "default cannot refer to parameter `{}` before it is bound",
                        callee.text
                    ),
                    callee.span.clone(),
                );
                return None;
            }
            let parameter = &function.parameters[*parameter];
            if let Some(id) = parameter.binding_id {
                self.references.push(Reference {
                    span: callee.span.clone(),
                    target: id,
                    kind: SymbolKind::Parameter,
                });
            }
            return self.call_function_value(call, body, scope, parameter.ty.as_ref(), "parameter");
        }
        let operation = if scope.resolver.family(callee.text).is_some() {
            None
        } else {
            scope.operation(
                callee.text.as_str(),
                call.argument_types.first().and_then(Option::as_ref),
                body.function,
            )
        };
        if let Some(operation) = &operation {
            if operation.functions.is_empty() {
                self.references.push(Reference {
                    span: callee.span.clone(),
                    target: operation.operation,
                    kind: SymbolKind::Operation,
                });
                self.report(
                    Code::NoMatch,
                    format!(
                        "no visible overload of operation `{}` accepts this receiver",
                        callee.text
                    ),
                    callee.span.clone(),
                );
                return None;
            }
            if interpolation::is_hole_call(callee.text.as_str(), call.arguments) {
                self.record_hole_signatures(call, scope, operation);
            }
            return self.resolve_candidates(
                call,
                body,
                scope,
                &operation.functions,
                CallKind::Operation(operation),
                &operation.specialized,
            );
        }
        let family = if callee.text == "Self" {
            let Some(owner) = function.owner.filter(|_| body.initializer_body) else {
                self.report(
                    Code::InvalidDelegation,
                    "Self can delegate only inside an initializer body".into(),
                    callee.span.clone(),
                );
                return None;
            };
            let name = owner.name;
            let delegated = scope
                .resolver
                .family(name)?
                .iter()
                .copied()
                .filter(|&target| scope.resolver.function(target).owner == Some(owner))
                .collect::<Vec<_>>();
            Some(Cow::Owned(delegated))
        } else if let Some((module, member)) = normalize(callee.text.as_str()).rsplit_once("::") {
            let owner = method_owner(scope.resolver.type_named(module)).or_else(|| {
                scope
                    .resolver
                    .builtin_alias(module)
                    .or_else(|| self.core.info(module))
                    .map(|info| MethodOwner::Builtin(info.primitive))
            });
            if let Some(key) = owner {
                let methods = scope.resolver.inherent_methods(key, Name::new(member));
                if methods.is_empty() {
                    scope
                        .resolver
                        .qualified(module, member)
                        .or_else(|| static_trait_functions(scope, &self.core, module, member))
                        .map(Cow::Owned)
                } else {
                    Some(Cow::Owned(methods))
                }
            } else {
                scope.resolver.qualified(module, member).map(Cow::Owned)
            }
        } else {
            scope.resolver.family(callee.text)
        };
        let Some(family) = family.filter(|family| !family.is_empty()) else {
            if scope.resolver.type_named(callee.text.as_str()).is_some() {
                self.report(
                    Code::InaccessibleInitializer,
                    format!("type `{}` has no accessible initializer", callee.text),
                    callee.span.clone(),
                );
                return None;
            }
            self.diagnostics.push(Code::UnknownFunction.diagnostic(
                format!("unknown function `{}`", callee.text),
                callee.span.clone(),
            ));
            return None;
        };

        let kind = if callee.text == "Self" {
            CallKind::Delegation
        } else {
            CallKind::Ordinary
        };
        self.resolve_candidates(call, body, scope, &family, kind, &[])
    }

    fn resolve_candidates(
        &mut self,
        call: CallSite<'_>,
        body: Body<'_>,
        scope: Scope<'_>,
        family: &[BodyKey],
        kind: CallKind<'_>,
        method_overrides: &[FunctionInfo],
    ) -> Option<Type> {
        let delegation = matches!(kind, CallKind::Delegation);
        let operation = match kind {
            CallKind::Operation(operation) => Some(operation),
            _ => None,
        };
        let CallSite {
            callee,
            span: call_span,
            arguments,
            argument_types,
            contextual,
            explicit_types,
        } = call;
        let functions = Functions {
            resolver: scope.resolver,
            specialized: method_overrides,
        };
        if let [index] = family
            && functions[*index].definition.is_struct()
            && let Err(error) = field_slots(arguments, &functions[*index])
        {
            let (code, message, span) = error.diagnostic(call_span);
            self.report(code, message, span);
            return None;
        }
        for argument in arguments {
            let (Some(Expr::DefaultArgument(span)), Some(label)) =
                (&argument.value, &argument.label)
            else {
                continue;
            };
            if !family.iter().any(|&index| {
                functions[index]
                    .parameters
                    .iter()
                    .any(|parameter| parameter.label == Some(label.text) && parameter.has_default)
            }) {
                self.report(
                    Code::MissingDefault,
                    format!("no overload has a default for `{}`", label.text),
                    span.clone(),
                );
                return None;
            }
        }
        let by_arity: Vec<_> = family
            .iter()
            .copied()
            .filter(|&index| {
                let parameters = &functions[index].parameters;
                arguments.len() <= parameters.len()
                    && arguments.len() >= parameters.iter().filter(|p| !p.has_default).count()
            })
            .collect();
        if by_arity.is_empty() {
            if let [index] = family {
                self.diagnostics.push(Code::ArgumentCount.diagnostic(
                    argument_count_message(functions[*index].parameters.len(), arguments.len()),
                    call_span.clone(),
                ));
            } else {
                self.diagnostics.push(Code::NoMatch.diagnostic(
                    format!("no overload of `{}` matches this call", callee.text),
                    callee.span.clone(),
                ));
            }
            return None;
        }

        let mut by_labels: Vec<_> = by_arity
            .iter()
            .copied()
            .filter_map(|index| {
                argument_slots(arguments, &functions[index]).map(|slots| (index, slots))
            })
            .collect();
        if by_labels.is_empty() {
            if let Some((code, message)) = pipeline_insertion_error(
                arguments,
                by_arity.iter().filter_map(|&index| {
                    functions[index]
                        .parameters
                        .first()
                        .map(|parameter| (parameter.label, parameter.mutable))
                }),
            ) {
                self.report(code, message, callee.span.clone());
                return None;
            }
            if let [index] = by_arity.as_slice() {
                let target = &functions[*index];
                if target
                    .parameters
                    .iter()
                    .any(|parameter| parameter.has_default)
                {
                    self.report(
                        Code::ArgumentLabel,
                        "arguments do not match the parameter labels and required slots".into(),
                        callee.span.clone(),
                    );
                } else {
                    self.check_arguments(arguments, target);
                }
            } else {
                self.diagnostics.push(Code::NoMatch.diagnostic(
                    format!("no overload of `{}` matches this call", callee.text),
                    callee.span.clone(),
                ));
            }
            return None;
        }

        if by_labels.iter().any(|(index, slots)| {
            mutation::matches_modes(call, slots, |slot| {
                functions[*index].parameters[slot].mutable
            })
        }) {
            by_labels.retain(|(index, slots)| {
                mutation::matches_modes(call, slots, |slot| {
                    functions[*index].parameters[slot].mutable
                })
            });
        }
        let mut by_types = Vec::new();
        let mut failure = None;
        let mut contextual_errors = Vec::new();
        let mut bound_failure = None;
        let coerce = |actual: &Type, expected: &_| scope.coercion(actual, expected, body.function);
        // In an operation family, a matched non-generic overload dominates any generic candidate
        // it is stronger than, so that candidate (and its bound and contextual checks) can be
        // skipped without changing the selection. Large families such as the bundled
        // `interpolate` overloads rely on this.
        let generic = |index: &BodyKey| !functions[*index].type_parameters.is_empty();
        if operation.is_some() && by_labels.len() > 4 {
            by_labels.sort_by_key(|(index, _)| generic(index));
        }
        let mut concrete: Vec<(BodyKey, &[usize])> = Vec::new();
        for (index, slots) in &by_labels {
            let target = &functions[*index];
            if operation.is_some()
                && generic(index)
                && concrete.iter().any(|(other, other_slots)| {
                    stronger_match(
                        &functions[*other],
                        other_slots,
                        target,
                        slots,
                        arguments,
                        true,
                    )
                })
            {
                continue;
            }
            let resolved;
            let argument_types = if contextual {
                let (types, diagnostics) =
                    match self.probe_contextual_arguments(call, body, scope, target, slots) {
                        Ok(probe) => probe,
                        Err(error) => {
                            failure = Some(error);
                            continue;
                        }
                    };
                if diagnostics
                    .iter()
                    .any(|diagnostic| !diagnostic.is_warning())
                {
                    contextual_errors = diagnostics;
                    continue;
                }
                resolved = types;
                &resolved
            } else {
                argument_types
            };
            match super::inference::match_call(
                target,
                explicit_types,
                argument_types,
                slots,
                arguments,
                &coerce,
            ) {
                Ok(substitutions) => {
                    if let Some(failure) =
                        scope.bound_failure(target, &substitutions, body.function)
                    {
                        bound_failure = Some(failure);
                    } else {
                        if target.type_parameters.is_empty() {
                            concrete.push((*index, slots));
                        }
                        by_types.push((*index, substitutions, slots));
                    }
                }
                Err(error) => failure = Some(error),
            }
        }
        if by_types.is_empty() {
            if let Some((code, message)) = bound_failure {
                self.report(code, message, call_span.clone());
                return None;
            }
            if by_labels.len() == 1 && !contextual_errors.is_empty() {
                self.diagnostics.extend(contextual_errors);
                return None;
            }
            if let [(index, _)] = by_labels.as_slice()
                && let Some(error) = failure
                && (matches!(
                    error,
                    super::inference::Mismatch::Escaping { .. }
                        | super::inference::Mismatch::Argument {
                            expected: Type::Function(_),
                            ..
                        }
                        | super::inference::Mismatch::Argument {
                            actual: Type::Function(_),
                            ..
                        }
                ) || explicit_types.is_some()
                    || !functions[*index].type_parameters.is_empty()
                    || matches!(functions[*index].return_type, Some(Type::Struct(_))))
            {
                if let Some(diagnostic) = error.diagnostic(&functions[*index], call_span, arguments)
                {
                    self.diagnostics.push(diagnostic);
                }
            } else {
                self.diagnostics.push(Code::NoMatch.diagnostic(
                    format!("no overload of `{}` matches this call", callee.text),
                    callee.span.clone(),
                ));
            }
            return None;
        }
        let applicable: Vec<_> = by_types.iter().map(|(index, _, _)| *index).collect();
        if by_types.len() > 1 {
            let dominated: HashSet<_> = by_types
                .iter()
                .filter_map(|(index, _, slots)| {
                    by_types
                        .iter()
                        .any(|(other, _, other_slots)| {
                            index != other
                                && (operation.is_some()
                                    || functions[*other].prefers_specific_overload)
                                && stronger_match(
                                    &functions[*other],
                                    other_slots,
                                    &functions[*index],
                                    slots,
                                    arguments,
                                    operation.is_some(),
                                )
                        })
                        .then_some(*index)
                })
                .collect();
            by_types.retain(|(index, _, _)| !dominated.contains(index));
        }
        if by_types.len() > 1 {
            let mut options: HashMap<Vec<(usize, String)>, usize> = HashMap::new();
            let mut diagnostic_span = callee.span.clone();
            if contextual {
                for (index, substitutions, slots) in &by_types {
                    let edits = arguments
                        .iter()
                        .zip(*slots)
                        .filter_map(|(arg, &slot)| {
                            let Expr::Collection {
                                target: None, span, ..
                            } = arg.value.as_ref()?
                            else {
                                return None;
                            };
                            let ty = functions[*index].parameters[slot]
                                .ty
                                .as_ref()?
                                .substitute(substitutions)?;
                            match &ty {
                                Type::Applied(Primitive::Vec, _) => {}
                                Type::Opaque(shape)
                                    if matches!(scope.resolver.type_named(shape.key.name.as_str()), Some(Type::Opaque(visible)) if visible.key == shape.key) => {}
                                Type::Trait(trait_type) if trait_type.default_storage.is_some() => {
                                }
                                Type::Struct(shape)
                                    if matches!(scope.resolver.type_named(shape.key.name.as_str()), Some(Type::Struct(visible)) if visible.key == shape.key) => {}
                                _ => return None,
                            }
                            Some((span.start, ty.to_string()))
                        })
                        .collect::<Vec<_>>();
                    *options.entry(edits).or_default() += 1;
                }
                if options.len() > 1
                    && let Some(value) = arguments
                        .iter()
                        .filter_map(|arg| arg.value.as_ref())
                        .find(|value| matches!(value, Expr::Collection { target: None, .. }))
                {
                    diagnostic_span = expression_span(value);
                }
            }
            let providers = operation
                .map(|operation| {
                    let mut candidates: Vec<_> = by_types
                        .iter()
                        .map(|(index, substitutions, _)| {
                            let signature = callable_signature(
                                callee
                                    .text
                                    .as_str()
                                    .rsplit("::")
                                    .next()
                                    .unwrap_or(callee.text.as_str()),
                                &functions[*index],
                                Some(substitutions),
                            );
                            let provider = operation
                                .providers
                                .get(index)
                                .map(String::as_str)
                                .unwrap_or("this file");
                            format!("{provider}: {}", signature.label)
                        })
                        .collect();
                    candidates.sort();
                    format!("; candidates: {}", candidates.join("; "))
                })
                .unwrap_or_default();
            let diagnostic = Code::AmbiguousCall.diagnostic(
                format!(
                    "call to `{}` is ambiguous between {} overloads{providers}",
                    callee.text,
                    by_types.len()
                ),
                diagnostic_span,
            );
            if let Some(operation) = operation {
                let mut choices: Vec<_> = by_types
                    .iter()
                    .filter_map(|(index, _, _)| {
                        let provider = operation.providers.get(index)?;
                        let verb = callee.text.as_str().rsplit("::").next()?.trim();
                        let qualifier = format!("{provider}::{verb}");
                        if qualifier == callee.text.as_str() {
                            return None;
                        }
                        let selection = scope.operation(
                            &qualifier,
                            argument_types.first().and_then(Option::as_ref),
                            body.function,
                        )?;
                        if applicable
                            .iter()
                            .filter(|index| selection.functions.contains(index))
                            .count()
                            != 1
                        {
                            return None;
                        }
                        Some(qualifier)
                    })
                    .collect();
                choices.sort_unstable();
                choices.dedup();
                for qualifier in choices {
                    self.call_fixes.push(super::model::CallFix {
                        diagnostic: diagnostic.clone(),
                        label: qualifier.clone(),
                        edits: vec![(callee.span.clone(), qualifier)],
                    });
                }
            }
            let mut default_edits = HashSet::new();
            for (index, _, slots) in &by_types {
                let target = &functions[*index];
                for (slot, parameter) in target.parameters.iter().enumerate() {
                    let Some(label) = parameter
                        .label
                        .filter(|_| parameter.has_default && !slots.contains(&slot))
                    else {
                        continue;
                    };
                    let insert = slots
                        .iter()
                        .position(|&existing| existing > slot)
                        .unwrap_or(slots.len());
                    let anchor = arguments.get(insert).or_else(|| arguments.last());
                    let offset = if insert < arguments.len() {
                        anchor.unwrap().span.start
                    } else {
                        anchor.map_or(call_span.end.saturating_sub(1), |arg| {
                            if arg.span.is_empty() {
                                call_span.end.saturating_sub(1)
                            } else {
                                arg.span.end
                            }
                        })
                    };
                    let mut edited = arguments.to_vec();
                    edited.insert(
                        insert,
                        Argument {
                            span: offset..offset,
                            label: Some(Text {
                                text: label,
                                span: offset..offset,
                            }),
                            value: Some(Expr::DefaultArgument(offset..offset)),
                        },
                    );
                    if applicable
                        .iter()
                        .filter(|&&index| argument_slots(&edited, &functions[index]).is_some())
                        .count()
                        != 1
                    {
                        continue;
                    }
                    let text = if insert < arguments.len() {
                        format!("{label}: default, ")
                    } else if arguments.last().is_some_and(|arg| !arg.span.is_empty()) {
                        format!(", {label}: default")
                    } else {
                        format!("{label}: default")
                    };
                    default_edits.insert((label, offset, text));
                }
            }
            let mut default_edits: Vec<_> = default_edits.into_iter().collect();
            default_edits.sort();
            for (label, offset, text) in default_edits {
                self.call_fixes.push(super::model::CallFix {
                    diagnostic: diagnostic.clone(),
                    label: format!("the default {label}"),
                    edits: vec![(offset..offset, text)],
                });
            }
            if options.len() > 1 {
                let mut options: Vec<_> = options
                    .into_iter()
                    .filter_map(|(edits, count)| (count == 1 && !edits.is_empty()).then_some(edits))
                    .collect();
                options.sort();
                for edits in options {
                    let label = edits
                        .iter()
                        .map(|(_, ty)| ty.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.call_fixes.push(super::model::CallFix {
                        diagnostic: diagnostic.clone(),
                        label,
                        edits: edits
                            .into_iter()
                            .map(|(offset, ty)| (offset..offset, format!("{ty} ")))
                            .collect(),
                    });
                }
            }
            self.diagnostics.push(diagnostic);
            return None;
        }

        let (index, substitutions, slots) = by_types.pop()?;
        let target = &functions[index];
        if matches!(
            target.const_intrinsic,
            Some(crate::eval::Intrinsic::ReflectGet | crate::eval::Intrinsic::ReflectIsVariant)
        ) {
            self.report(
                Code::TraitImpl,
                "reflected projections require a compile-time member in a derive template".into(),
                callee.span.clone(),
            );
            return None;
        }
        let needs_function_expected = arguments.iter().any(|argument| {
            let Some(Expr::Name(name)) = &argument.value else {
                return false;
            };
            scope
                .resolver
                .name(name.text)
                .is_some_and(|indices| indices.len() > 1)
                || payload_variant_name(name.text.as_str(), scope)
        });
        let contextual_types;
        let observed_arguments = if contextual || needs_function_expected {
            contextual_types =
                self.contextual_arguments(arguments, body, scope, target, slots, &substitutions);
            &contextual_types
        } else {
            argument_types
        };
        self.check_call_places(
            call,
            slots,
            |slot| {
                let parameter = &target.parameters[slot];
                mutation::Slot {
                    label: parameter.label,
                    mutable: parameter.mutable,
                    ty: parameter
                        .ty
                        .as_ref()
                        .and_then(|ty| ty.substitute(&substitutions)),
                }
            },
            body,
            scope,
        );
        let value_errors = if method_overrides
            .iter()
            .any(|method| method.body == target.body)
        {
            target
                .effect_clause
                .as_ref()
                .map(|effects| effects.substitute(&substitutions))
        } else {
            None
        };
        let specialized = arguments.iter().any(Argument::is_partial_hole);
        if specialized {
            self.callable_applications
                .push(super::model::CallableApplication {
                    span: call_span.clone(),
                    target: Some(target.body),
                    slots: slots.to_vec(),
                    parameter_count: target.parameters.len(),
                    mutable: target.parameters.iter().any(|parameter| parameter.mutable),
                    receiver: arguments
                        .first()
                        .is_some_and(|argument| argument.span.is_empty()),
                });
        }
        if !specialized {
            let first = slots
                .iter()
                .position(|slot| *slot == 0)
                .and_then(|index| arguments[index].value.as_ref());
            match target.const_intrinsic {
                Some(crate::eval::Intrinsic::TypeTest) => self.record_type_test(
                    call_span,
                    first,
                    substitutions.first().and_then(Option::as_ref),
                    body,
                    scope,
                ),
                _ if !target.contracts.is_empty() => {
                    let contracts = scope.resolver.contracts(target.body);
                    if let Some(contracts) = contracts.map_types(|ty| ty.substitute(&substitutions))
                    {
                        self.record_implications(
                            call_span, arguments, slots, &contracts, body, scope,
                        );
                    }
                }
                _ => {}
            }
        }
        let mut effect_arguments = scope.effect_arguments(target, &substitutions, body.function);
        effect_arguments.extend(super::inference::infer_effect_arguments(
            target,
            observed_arguments,
            slots,
        ));
        if target.role == Some(super::lang::CallableRole::ProvideOne) {
            self.check_provide_one(
                arguments,
                slots,
                observed_arguments,
                &mut effect_arguments,
                call_span.clone(),
                scope,
            );
        }
        let call_target = super::effects::CallTarget {
            id: target.body,
            substitutions,
            value_errors,
            effect_arguments,
            handles_errors: false,
        };
        self.use_function(body, index);
        if !body.unreachable && !specialized {
            self.effects.push(super::effects::Effect {
                caller: (!body.pure).then_some(body.function.body),
                target: call_target.clone(),
                span: call_span.clone(),
                delegation,
            });
        }
        self.references.push(Reference {
            span: callee.span.clone(),
            target: target.definition,
            kind: if target.definition.is_struct() {
                SymbolKind::Struct
            } else {
                SymbolKind::Function
            },
        });
        self.bind_argument_labels(arguments, target, slots);
        let exits_through_callback = !specialized
            && observed_arguments.iter().zip(arguments).zip(slots).any(
                |((actual, argument), &slot)| {
                    target.defers_argument(slot)
                        && matches!(actual, Some(Type::Function(callback))
                        if callback.return_type.is_never() && !callback.effects.may_throw())
                        && argument.value.as_ref().is_some_and(|value| {
                            self.crossed_lambdas.contains(&expression_span(value).start)
                        })
                },
            );
        let result = if exits_through_callback {
            Some(Type::Builtin(Primitive::Never))
        } else if specialized {
            if argument_types
                .iter()
                .any(|ty| matches!(ty, Some(Type::Builtin(Primitive::Never))))
            {
                Some(Type::Builtin(Primitive::Never))
            } else {
                Some(
                    partial_application_type(target, arguments, slots, &call_target.substitutions)
                        .apply_effect_arguments(&call_target.effect_arguments),
                )
            }
        } else {
            target
                .return_type
                .as_ref()
                .and_then(|ty| ty.substitute(&call_target.substitutions))
                .map(|ty| {
                    if call_target.effect_arguments.is_empty() {
                        ty
                    } else {
                        ty.apply_effect_arguments(&call_target.effect_arguments)
                    }
                })
                .map(|ty| scope.materialize(ty, body.function))
        };
        if operation.is_some()
            || !target.type_parameters.is_empty()
            || is_constructor(target)
            || target.parameters.iter().any(|p| p.has_default)
            || arguments
                .first()
                .is_some_and(|argument| argument.span.is_empty())
            || callee.text.as_str().contains("::")
        {
            let name = if callee.text == "Self" {
                target
                    .return_type
                    .as_ref()
                    .map_or(callee.text, |ty| match ty {
                        Type::Struct(shape) => shape.key.name,
                        _ => callee.text,
                    })
            } else {
                callee.text
            };
            let signature = effect_signature(
                name.as_str(),
                target,
                Some(&call_target.substitutions),
                &call_target.effect_arguments,
            );
            self.calls.push(ResolvedCall {
                target: call_target,
                span: callee.span.clone(),
                signature: signature.label,
                parameters: signature
                    .parameters
                    .into_iter()
                    .map(|parameter| parameter.signature)
                    .collect(),
                slots: slots.to_vec(),
                implicit_receiver: arguments
                    .first()
                    .is_some_and(|argument| argument.span.is_empty()),
            });
        }
        result
    }

    fn check_arguments(&mut self, arguments: &[Argument], target: &FunctionInfo) {
        for (index, argument) in arguments.iter().enumerate() {
            let Some(parameter) = target.parameters.get(index) else {
                break;
            };
            match (
                parameter.label,
                argument.label.as_ref().map(|label| label.text),
            ) {
                (Some(expected), Some(actual)) if expected == actual => {}
                (Some(expected), Some(actual)) => {
                    self.diagnostics.push(
                        Code::ArgumentLabel.diagnostic(
                            format!(
                                "expected label `{expected}` for argument {}, found `{actual}`",
                                index + 1
                            ),
                            argument
                                .label
                                .as_ref()
                                .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                        ),
                    );
                }
                (Some(expected), None) => {
                    self.diagnostics.push(Code::ArgumentLabel.diagnostic(
                        format!("expected label `{expected}` for argument {}", index + 1),
                        argument.span.clone(),
                    ));
                }
                (None, Some(_)) => {
                    self.diagnostics.push(
                        Code::ArgumentLabel.diagnostic(
                            format!("argument {} is positional", index + 1),
                            argument
                                .label
                                .as_ref()
                                .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                        ),
                    );
                }
                (None, None) => {}
            }
        }
    }

    fn bind_argument_labels(
        &mut self,
        arguments: &[Argument],
        target: &FunctionInfo,
        slots: &[usize],
    ) {
        for (argument, &index) in arguments.iter().zip(slots) {
            let Some(parameter) = target.parameters.get(index) else {
                break;
            };
            if parameter.label.is_some()
                && let (Some(id), Some(label)) = (parameter.label_id, &argument.label)
            {
                self.references.push(Reference {
                    span: label.span.clone(),
                    target: id,
                    kind: if matches!(id, DefKey::Field { .. }) {
                        SymbolKind::Field
                    } else {
                        SymbolKind::ArgumentLabel
                    },
                });
            }
        }
    }
}

fn is_constructor(function: &FunctionInfo) -> bool {
    function.owner.is_some() || function.definition.is_struct()
}

fn enum_variant_symbols(shape: &records::EnumShape) -> Vec<EnumVariantSymbol> {
    shape
        .variants
        .iter()
        .filter_map(|variant| {
            let name = variant.name?;
            let (signature, has_payload) = match &variant.payload {
                records::VariantShapePayload::Unit => (format!(".{name}"), false),
                records::VariantShapePayload::Positional(ty) => {
                    let payload = ty.as_ref().map_or_else(|| "?".into(), ToString::to_string);
                    (format!(".{name}({payload})"), true)
                }
                records::VariantShapePayload::Named(fields) => {
                    let params = fields
                        .iter()
                        .map(|(field, ty)| {
                            let ty = ty.as_ref().map_or_else(|| "?".into(), ToString::to_string);
                            match field {
                                Some(field) => format!("{field}: {ty}"),
                                None => ty,
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    (format!(".{name}({params})"), true)
                }
            };
            Some(EnumVariantSymbol {
                name,
                signature,
                has_payload,
            })
        })
        .collect()
}

fn named_variant_signature(
    enum_name: &str,
    variant_name: &str,
    fields: &[(Option<Name>, Option<Type>)],
) -> CallableSignature {
    let parameters: Vec<_> = fields
        .iter()
        .map(|(name, ty)| {
            let rendered = ty.as_ref().map_or_else(|| "?".into(), ToString::to_string);
            CallableParameter {
                label: *name,
                has_default: false,
                signature: match name {
                    Some(name) => format!("{name}: {rendered}"),
                    None => rendered,
                },
            }
        })
        .collect();
    let params = parameters
        .iter()
        .map(|parameter| parameter.signature.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    CallableSignature {
        label: format!("{enum_name}::{variant_name}({params})"),
        parameters,
        field_order: true,
    }
}

fn callable_signature(
    name: &str,
    target: &FunctionInfo,
    substitutions: Option<&[Option<Type>]>,
) -> CallableSignature {
    effect_signature(name, target, substitutions, &[])
}

fn effect_signature(
    name: &str,
    target: &FunctionInfo,
    substitutions: Option<&[Option<Type>]>,
    effects: &[(Name, EffectSet)],
) -> CallableSignature {
    let render_type = |ty: Option<&Type>| {
        ty.and_then(|ty| {
            substitutions.map_or_else(|| Some(ty.clone()), |types| ty.substitute(types))
        })
        .map_or_else(
            || "?".into(),
            |ty| ty.apply_effect_arguments(effects).to_string(),
        )
    };
    let parameters: Vec<_> = target
        .parameters
        .iter()
        .map(|parameter| CallableParameter {
            label: parameter.label,
            has_default: parameter.has_default,
            signature: format!(
                "{}{}{}",
                parameter.signature_prefix,
                render_type(parameter.ty.as_ref()),
                parameter.signature_suffix
            ),
        })
        .collect();
    let params = parameters
        .iter()
        .map(|parameter| parameter.signature.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut label = if is_constructor(target) {
        format!("{name}({params})")
    } else {
        let visibility = if target.public { "pub " } else { "" };
        let generics = if substitutions.is_none()
            && (!target.type_parameters.is_empty() || !target.effect_parameters.is_empty())
        {
            let names: Vec<_> = target
                .type_parameters
                .iter()
                .map(ToString::to_string)
                .chain(
                    target
                        .effect_parameters
                        .iter()
                        .map(|(name, _)| format!("effect {name}")),
                )
                .collect();
            format!("<{}>", names.join(", "))
        } else {
            String::new()
        };
        format!(
            "{visibility}fn {name}{generics}({params}) -> {}",
            render_type(target.return_type.as_ref())
        )
    };
    if let Some(clause) = &target.effect_clause {
        let clause = substitutions.map_or_else(|| clause.clone(), |types| clause.substitute(types));
        if let Some(effect_label) = clause.apply_arguments(effects).label() {
            label.push(' ');
            label.push_str(&effect_label);
        }
    } else if let Some(error) = &target.error_type {
        let displayed = substitutions.and_then(|substitutions| error.substitute(substitutions));
        let name = displayed.as_ref().unwrap_or(error);
        label.push_str(&format!(" throws {name}"));
    }
    if let Some(requires) = &target.requires_clause
        && !requires.is_empty()
    {
        let names: Vec<_> = requires
            .iter()
            .map(|requirement| requirement.name.to_string())
            .collect();
        label.push_str(&format!(" requires {}", names.join(", ")));
    }
    CallableSignature {
        label,
        parameters,
        field_order: target.definition.is_struct(),
    }
}

fn stronger_match(
    left: &FunctionInfo,
    left_slots: &[usize],
    right: &FunctionInfo,
    right_slots: &[usize],
    arguments: &[Argument],
    prefer_fewer_defaults: bool,
) -> bool {
    let mut stricter = false;
    for ((&left_slot, &right_slot), argument) in left_slots.iter().zip(right_slots).zip(arguments) {
        if matches!(argument.value, Some(Expr::DefaultArgument(_))) {
            continue;
        }
        let left = left.parameters[left_slot].ty.as_ref().map(shape_type);
        let right = right.parameters[right_slot].ty.as_ref().map(shape_type);
        let (Some(left), Some(right)) = (left, right) else {
            continue;
        };
        let Some(strict) = specificity(&left, &right) else {
            return false;
        };
        stricter |= strict;
    }
    let defaults = arguments
        .iter()
        .filter(|argument| matches!(argument.value, Some(Expr::DefaultArgument(_))))
        .count();
    stricter
        || prefer_fewer_defaults
            && left.parameters.len() - left_slots.len() + defaults
                < right.parameters.len() - right_slots.len() + defaults
}

fn specificity(left: &ShapeType, right: &ShapeType) -> Option<bool> {
    match (left, right) {
        (ShapeType::Parameter(_), ShapeType::Parameter(_)) => Some(false),
        (_, ShapeType::Parameter(_)) => Some(true),
        (ShapeType::Applied(a, left), ShapeType::Applied(b, right)) if a == b => left
            .iter()
            .zip(right)
            .try_fold(false, |strict, (left, right)| {
                Some(strict | specificity(left, right)?)
            }),
        (ShapeType::Struct(a, left), ShapeType::Struct(b, right))
        | (ShapeType::Enum(a, left), ShapeType::Enum(b, right))
        | (ShapeType::Opaque(a, left), ShapeType::Opaque(b, right))
            if a == b =>
        {
            left.iter()
                .zip(right)
                .try_fold(false, |strict, (left, right)| {
                    Some(strict | specificity(left, right)?)
                })
        }
        _ => (left == right).then_some(false),
    }
}

fn inserted_topic_argument(span: &Range<usize>) -> Argument {
    let hole = span.start..span.start;
    Argument {
        span: hole.clone(),
        label: None,
        value: Some(Expr::Dollar {
            span: hole,
            kind: DollarKind::Topic,
        }),
    }
}

fn is_inserted_pipe_topic(argument: &Argument) -> bool {
    argument.label.is_none()
        && matches!(
            &argument.value,
            Some(Expr::Dollar {
                kind: DollarKind::Topic,
                span,
            }) if span.is_empty()
        )
}

fn pipeline_insertion_error(
    arguments: &[Argument],
    first_slots: impl IntoIterator<Item = (Option<Name>, bool)>,
) -> Option<(Code, String)> {
    if !arguments.first().is_some_and(is_inserted_pipe_topic) {
        return None;
    }
    let mut slots = first_slots.into_iter().peekable();
    slots.peek()?;
    let slots: Vec<_> = slots.collect();
    if slots.iter().all(|(_, mutable)| *mutable) {
        return Some((
            Code::PipelineVarSlot,
            "a pipeline passes values; the first slot needs a writable place".into(),
        ));
    }
    let mut labeled = None;
    for (label, _) in slots {
        let name = label?;
        if labeled.is_none() {
            labeled = Some(name);
        }
    }
    let message = match labeled {
        Some(name) => {
            format!("pipeline input is inserted as the first argument, which is labeled `{name}`")
        }
        None => "pipeline input is inserted as the first unlabeled argument".into(),
    };
    Some((Code::PipelineInsertion, message))
}

pub(super) fn stage_uses_topic(expression: &Expr) -> bool {
    topic_in(expression, true)
}

fn topic_in(expression: &Expr, at_stage_root: bool) -> bool {
    match expression {
        Expr::Jump { value, .. } => value.as_deref().is_some_and(|value| topic_in(value, false)),
        Expr::Match {
            scrutinee, arms, ..
        } => {
            topic_in(scrutinee, false)
                || arms.iter().any(|arm| {
                    arm.guard
                        .as_ref()
                        .is_some_and(|guard| topic_in(guard, false))
                        || arm
                            .value
                            .as_ref()
                            .is_some_and(|value| topic_in(value, at_stage_root))
                })
        }
        Expr::Dollar {
            kind: DollarKind::Topic,
            ..
        } => true,
        Expr::Pipeline { .. } => false,
        Expr::Compose { left, stage, .. } => topic_in(left, false) || topic_in(stage, false),
        Expr::Lambda { body, .. } if at_stage_root => block_uses_topic(body),
        Expr::Block(block) if at_stage_root => block_uses_topic(block),
        Expr::Lambda { .. } | Expr::Block(_) => false,
        Expr::Call {
            callee, arguments, ..
        }
        | Expr::PartialApply {
            callee, arguments, ..
        } => {
            callee
                .as_deref()
                .is_some_and(|callee| topic_in(callee, false))
                || arguments.iter().any(|argument| {
                    argument
                        .value
                        .as_ref()
                        .is_some_and(|value| topic_in(value, false))
                })
        }
        Expr::Field { base, .. } | Expr::Borrow { target: base, .. } => topic_in(base, false),
        Expr::If {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            topic_in(condition, false)
                || (at_stage_root
                    && (block_uses_topic(then_branch)
                        || else_branch
                            .as_ref()
                            .is_some_and(|branch| block_uses_topic(branch))))
        }
        Expr::Collection { items, .. } => items.iter().any(|item| {
            item.key.as_ref().is_some_and(|key| topic_in(key, false))
                || topic_in(&item.value, false)
        }),
        Expr::Construct { arguments, .. }
        | Expr::VariantShorthand {
            arguments: Some(arguments),
            ..
        } => arguments.iter().any(|argument| {
            argument
                .value
                .as_ref()
                .is_some_and(|value| topic_in(value, false))
        }),
        _ => false,
    }
}

fn block_uses_topic(block: &Block) -> bool {
    block.statements.iter().any(|statement| match statement {
        Statement::Defer(defer) => block_uses_topic(&defer.body),
        Statement::While(loop_) => {
            loop_
                .condition
                .as_ref()
                .is_some_and(|condition| topic_in(condition, false))
                || block_uses_topic(&loop_.body)
        }
        Statement::For(loop_) => {
            loop_
                .iterable
                .as_ref()
                .is_some_and(|iterable| topic_in(iterable, false))
                || block_uses_topic(&loop_.body)
        }
        Statement::Binding(binding) => {
            binding
                .value
                .as_ref()
                .is_some_and(|value| topic_in(value, false))
                || binding.else_branch.as_deref().is_some_and(block_uses_topic)
        }
        Statement::Assignment { target, value, .. } => {
            target
                .as_ref()
                .is_some_and(|target| topic_in(target, false))
                || value.as_ref().is_some_and(|value| topic_in(value, false))
        }
        Statement::Expression { value, .. } => {
            value.as_ref().is_some_and(|value| topic_in(value, false))
        }
    }) || block
        .tail
        .as_ref()
        .is_some_and(|tail| topic_in(tail, false))
}

fn partial_application_type(
    target: &FunctionInfo,
    arguments: &[Argument],
    slots: &[usize],
    substitutions: &[Option<Type>],
) -> Type {
    remaining_parameters(
        target
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                (
                    index,
                    parameter.label,
                    parameter.binding.as_ref().map(|binding| binding.text),
                    parameter.ty.clone().unwrap_or(Type::Hole),
                    parameter.has_default,
                    parameter.mutable,
                )
            }),
        arguments,
        slots,
        substitutions,
        super::effects::declared(target).substitute(substitutions),
        target
            .return_type
            .as_ref()
            .and_then(|ty| ty.substitute(substitutions))
            .unwrap_or(Type::Hole),
    )
}

fn remaining_parameters(
    parameters: impl IntoIterator<Item = (usize, Option<Name>, Option<Name>, Type, bool, bool)>,
    arguments: &[Argument],
    slots: &[usize],
    substitutions: &[Option<Type>],
    effects: EffectSet,
    return_type: Type,
) -> Type {
    let remaining = parameters
        .into_iter()
        .filter_map(|(index, label, binding, ty, has_default, mutable)| {
            let supplied = slots.iter().position(|&slot| slot == index);
            let keep = match supplied {
                Some(argument) => arguments[argument].is_partial_hole(),
                None => true,
            };
            keep.then(|| FunctionParam {
                mutable,
                label,
                binding,
                ty: ty.substitute(substitutions).unwrap_or(ty),
                has_default,
            })
        })
        .collect();
    Type::function(remaining, return_type, effects)
}

fn partial_function_value(
    function: &super::types::FunctionType,
    arguments: &[Argument],
    argument_types: &[Option<Type>],
    slots: &[usize],
) -> Type {
    if argument_types
        .iter()
        .any(|ty| matches!(ty, Some(Type::Builtin(Primitive::Never))))
    {
        return Type::Builtin(Primitive::Never);
    }
    remaining_parameters(
        function
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                (
                    index,
                    parameter.label,
                    parameter.binding,
                    parameter.ty.clone(),
                    parameter.has_default,
                    parameter.mutable,
                )
            }),
        arguments,
        slots,
        &[],
        function.effects.clone(),
        function.return_type.clone(),
    )
}

/// A block around explicit callable operators groups the callable rather than introducing
/// an implicit lambda. A block using implicit parameters remains a lambda.
pub(super) fn grouped_callable_stage(expression: &Expr) -> bool {
    match expression {
        Expr::PartialApply { .. } | Expr::Compose { .. } => true,
        Expr::Block(block) => {
            implicit_indices_in_block(block).is_empty()
                && block.tail.as_ref().is_some_and(|tail| {
                    matches!(tail, Expr::PartialApply { .. } | Expr::Compose { .. })
                })
        }
        _ => false,
    }
}

fn compose_adapter_expected(
    left: &super::types::FunctionType,
    expected: Option<&Type>,
) -> Option<Type> {
    let return_type = match expected {
        Some(Type::Function(function)) => function.return_type.clone(),
        Some(other) => other.clone(),
        None => return None,
    };
    Some(Type::function(
        vec![FunctionParam {
            mutable: false,
            label: None,
            binding: None,
            ty: left.return_type.clone(),
            has_default: false,
        }],
        return_type,
        EffectSet::default(),
    ))
}

fn composition_mismatch(
    left: &super::types::FunctionType,
    right: &super::types::FunctionType,
) -> Option<String> {
    let [first, rest @ ..] = right.parameters.as_slice() else {
        return Some("this composition stage cannot accept the previous result".into());
    };
    if first.mutable {
        return Some("this composition stage needs a value parameter".into());
    }
    if first.label.is_some() {
        return Some(
            "this composition stage needs a labeled argument; use a lambda adapter".into(),
        );
    }
    if rest.iter().any(|parameter| !parameter.has_default) {
        return Some("this composition stage cannot accept the previous result".into());
    }
    if differs(&first.ty, &left.return_type) {
        return Some(format!(
            "this composition stage expected `{}`, found `{}`",
            first.ty, left.return_type
        ));
    }
    None
}

fn function_value_slots(
    arguments: &[Argument],
    function: &super::types::FunctionType,
) -> Option<Vec<usize>> {
    let mut next = 0;
    let mut slots = Vec::new();
    for argument in arguments {
        let label = argument.label.as_ref().map(|label| label.text);
        while function.parameters.get(next)?.label != label {
            if label.is_none() || !function.parameters[next].has_default {
                return None;
            }
            next += 1;
        }
        if matches!(argument.value, Some(Expr::DefaultArgument(_)))
            && !function.parameters[next].has_default
        {
            return None;
        }
        slots.push(next);
        next += 1;
    }
    function.parameters[next..]
        .iter()
        .all(|parameter| parameter.has_default)
        .then_some(slots)
}

fn argument_slots(arguments: &[Argument], target: &FunctionInfo) -> Option<Vec<usize>> {
    if target.definition.is_struct() {
        return field_slots(arguments, target).ok();
    }
    slots_for_parameters(arguments, &target.parameters)
}

fn slots_for_parameters(arguments: &[Argument], parameters: &[Parameter]) -> Option<Vec<usize>> {
    let mut next = 0;
    let mut slots = Vec::new();
    for argument in arguments {
        let label = argument.label.as_ref().map(|label| label.text);
        while parameters.get(next)?.label != label {
            if label.is_none() || !parameters[next].has_default {
                return None;
            }
            next += 1;
        }
        if matches!(argument.value, Some(Expr::DefaultArgument(_))) && !parameters[next].has_default
        {
            return None;
        }
        slots.push(next);
        next += 1;
    }
    parameters[next..]
        .iter()
        .all(|parameter| parameter.has_default)
        .then_some(slots)
}

enum FieldError<'t> {
    Unlabeled(Range<usize>),
    Unknown(&'t Text),
    Duplicate(&'t Text),
    NoDefault(&'t Text),
    Missing(Name),
}

impl FieldError<'_> {
    fn diagnostic(self, span: &Range<usize>) -> (Code, String, Range<usize>) {
        match self {
            Self::Unlabeled(span) => (
                Code::UnlabeledField,
                "constructor arguments require field labels".into(),
                span,
            ),
            Self::Unknown(label) => (
                Code::UnknownField,
                format!("unknown constructor field `{}`", label.text),
                label.span.clone(),
            ),
            Self::Duplicate(label) => (
                Code::DuplicateField,
                format!(
                    "constructor field `{}` is supplied more than once",
                    label.text
                ),
                label.span.clone(),
            ),
            Self::NoDefault(label) => (
                Code::MissingDefault,
                format!("parameter `{}` has no default", label.text),
                label.span.clone(),
            ),
            Self::Missing(label) => (
                Code::MissingField,
                format!("missing required field `{label}`"),
                span.clone(),
            ),
        }
    }
}

fn field_slots<'s>(
    arguments: &'s [Argument],
    target: &'s FunctionInfo,
) -> Result<Vec<usize>, FieldError<'s>>
where
{
    let mut slots = Vec::new();
    for argument in arguments {
        let Some(label) = argument.label.as_ref() else {
            return Err(FieldError::Unlabeled(argument.span.clone()));
        };
        let Some(slot) = target
            .parameters
            .iter()
            .position(|parameter| parameter.label == Some(label.text))
        else {
            return Err(FieldError::Unknown(label));
        };
        if matches!(argument.value, Some(Expr::DefaultArgument(_)))
            && !target.parameters[slot].has_default
        {
            return Err(FieldError::NoDefault(label));
        }
        if slots.contains(&slot) {
            return Err(FieldError::Duplicate(label));
        }
        slots.push(slot);
    }
    if let Some((_, parameter)) = target
        .parameters
        .iter()
        .enumerate()
        .find(|(index, parameter)| !parameter.has_default && !slots.contains(index))
        && let Some(label) = parameter.label
    {
        return Err(FieldError::Missing(label));
    }
    Ok(slots)
}

fn header<'s>(function: &Function, source: SourceText<'s>) -> &'s str {
    let end = function
        .body
        .as_ref()
        .map_or(function.span.end, |body| body.span.start);
    source
        .get(function.header_start..end)
        .unwrap_or_default()
        .trim_end()
}

fn parameter_signature<'s>(
    parameter: &crate::syntax::ast::Parameter,
    source: SourceText<'s>,
) -> &'s str {
    source
        .get(parameter.span.clone())
        .unwrap_or_default()
        .trim_end()
}

fn name(text: &Text) -> SpannedName {
    SpannedName {
        text: text.text,
        span: text.span.clone(),
    }
}

fn variant_substitutions(
    shape: &records::EnumShape,
    expected: Option<&Type>,
    explicit: Option<&[Type]>,
) -> Result<Vec<Option<Type>>, usize> {
    let mut substitutions = vec![None; shape.arity];
    if let Some(explicit) = explicit {
        if explicit.len() != shape.arity {
            return Err(explicit.len());
        }
        for (slot, ty) in substitutions.iter_mut().zip(explicit) {
            *slot = Some(ty.clone());
        }
        return Ok(substitutions);
    }
    if let Some(Type::Enum(expected)) = expected
        && expected.key == shape.key
        && expected.arguments.len() == shape.arity
    {
        for (slot, ty) in substitutions.iter_mut().zip(expected.arguments.iter()) {
            // A hole means "still unbound", not a concrete argument to keep.
            if !matches!(ty, Type::Hole) {
                *slot = Some(ty.clone());
            }
        }
    }
    Ok(substitutions)
}

fn bind_type(
    expected: &Type,
    actual: &Type,
    substitutions: &mut [Option<Type>],
) -> Result<(), (Type, Type)> {
    bind_type_parameters(expected, actual, substitutions, None)
}

fn bind_type_parameters(
    expected: &Type,
    actual: &Type,
    substitutions: &mut [Option<Type>],
    binder: Option<&FunctionKey>,
) -> Result<(), (Type, Type)> {
    if actual.is_never() {
        return Ok(());
    }
    if let Type::Parameter {
        function, index, ..
    } = expected
        && binder.is_none_or(|binder| binder == function.as_ref())
    {
        if let Some(previous) = &substitutions[*index] {
            if actual != previous && !actual.inhabits(previous) {
                return Err((previous.clone(), actual.clone()));
            }
        } else {
            substitutions[*index] = Some(actual.clone());
        }
        return Ok(());
    }
    if let (Type::Struct(left), Type::Struct(right))
    | (Type::Enum(left), Type::Enum(right))
    | (Type::Opaque(left), Type::Opaque(right)) = (expected, actual)
        && left.key == right.key
        && left.arguments.len() == right.arguments.len()
    {
        for (expected, actual) in left.arguments.iter().zip(right.arguments.iter()) {
            bind_type_parameters(expected, actual, substitutions, binder)?;
        }
        return Ok(());
    }
    if let (Type::Applied(left, expected_args), Type::Applied(right, actual_args)) =
        (expected, actual)
        && left == right
    {
        for (expected, actual) in expected_args.iter().zip(actual_args.iter()) {
            bind_type_parameters(expected, actual, substitutions, binder)?;
        }
        return Ok(());
    }
    if actual.inhabits(expected) {
        Ok(())
    } else {
        Err((expected.clone(), actual.clone()))
    }
}

fn named_variant_slots<'s>(
    arguments: &'s [Argument],
    fields: &[(Option<Name>, Option<Type>)],
) -> Result<Vec<usize>, FieldError<'s>> {
    let mut slots = Vec::new();
    for argument in arguments {
        let Some(label) = argument.label.as_ref() else {
            return Err(FieldError::Unlabeled(argument.span.clone()));
        };
        let Some(slot) = fields
            .iter()
            .position(|(name, _)| *name == Some(label.text))
        else {
            return Err(FieldError::Unknown(label));
        };
        if slots.contains(&slot) {
            return Err(FieldError::Duplicate(label));
        }
        slots.push(slot);
    }
    if let Some((_, (Some(name), _))) = fields
        .iter()
        .enumerate()
        .find(|(index, _)| !slots.contains(index))
    {
        return Err(FieldError::Missing(*name));
    }
    Ok(slots)
}

fn argument_count_message(expected: usize, found: usize) -> String {
    let noun = if expected == 1 {
        "argument"
    } else {
        "arguments"
    };
    format!("expected {expected} {noun}, found {found}")
}

fn implicit_parameter_name(index: u32) -> Name {
    Name::new(&format!("${index}"))
}

fn implicit_indices_in_block(block: &Block) -> BTreeSet<u32> {
    let mut indices = BTreeSet::new();
    for statement in &block.statements {
        match statement {
            Statement::Defer(defer) => indices.extend(implicit_indices_in_block(&defer.body)),
            Statement::While(loop_) => {
                if let Some(condition) = &loop_.condition {
                    collect_implicit_indices(condition, &mut indices);
                }
                indices.extend(implicit_indices_in_block(&loop_.body));
            }
            Statement::For(loop_) => {
                if let Some(iterable) = &loop_.iterable {
                    collect_implicit_indices(iterable, &mut indices);
                }
                indices.extend(implicit_indices_in_block(&loop_.body));
            }
            Statement::Binding(binding) => {
                if let Some(value) = &binding.value {
                    collect_implicit_indices(value, &mut indices);
                }
                if let Some(branch) = &binding.else_branch {
                    indices.extend(implicit_indices_in_block(branch));
                }
            }
            Statement::Assignment { target, value, .. } => {
                if let Some(target) = target {
                    collect_implicit_indices(target, &mut indices);
                }
                if let Some(value) = value {
                    collect_implicit_indices(value, &mut indices);
                }
            }
            Statement::Expression { value, .. } => {
                if let Some(value) = value {
                    collect_implicit_indices(value, &mut indices);
                }
            }
        }
    }
    if let Some(tail) = &block.tail {
        collect_implicit_indices(tail, &mut indices);
    }
    indices
}

fn collect_implicit_indices(expression: &Expr, into: &mut BTreeSet<u32>) {
    match expression {
        Expr::Dollar {
            kind: DollarKind::Implicit(index),
            ..
        } => {
            into.insert(*index);
        }
        Expr::Lambda { .. } => {}
        Expr::Block(block) => {
            if implicit_indices_in_block(block).is_empty() {
                for statement in &block.statements {
                    match statement {
                        Statement::Defer(defer) => {
                            into.extend(implicit_indices_in_block(&defer.body))
                        }
                        Statement::While(loop_) => {
                            if let Some(condition) = &loop_.condition {
                                collect_implicit_indices(condition, into);
                            }
                            into.extend(implicit_indices_in_block(&loop_.body));
                        }
                        Statement::For(loop_) => {
                            if let Some(iterable) = &loop_.iterable {
                                collect_implicit_indices(iterable, into);
                            }
                            into.extend(implicit_indices_in_block(&loop_.body));
                        }
                        Statement::Binding(binding) => {
                            if let Some(value) = &binding.value {
                                collect_implicit_indices(value, into);
                            }
                        }
                        Statement::Assignment { target, value, .. } => {
                            if let Some(target) = target {
                                collect_implicit_indices(target, into);
                            }
                            if let Some(value) = value {
                                collect_implicit_indices(value, into);
                            }
                        }
                        Statement::Expression { value, .. } => {
                            if let Some(value) = value {
                                collect_implicit_indices(value, into);
                            }
                        }
                    }
                }
                if let Some(tail) = &block.tail {
                    collect_implicit_indices(tail, into);
                }
            }
        }
        Expr::Pipeline { left, stage, .. } | Expr::Compose { left, stage, .. } => {
            collect_implicit_indices(left, into);
            collect_implicit_indices(stage, into);
        }
        Expr::Call {
            callee, arguments, ..
        }
        | Expr::PartialApply {
            callee, arguments, ..
        } => {
            if let Some(callee) = callee {
                collect_implicit_indices(callee, into);
            }
            for argument in arguments {
                if let Some(value) = &argument.value {
                    collect_implicit_indices(value, into);
                }
            }
        }
        Expr::Field { base, .. } | Expr::Borrow { target: base, .. } => {
            collect_implicit_indices(base, into)
        }
        Expr::Jump {
            value: Some(value), ..
        } => collect_implicit_indices(value, into),
        Expr::Match {
            scrutinee, arms, ..
        } => {
            collect_implicit_indices(scrutinee, into);
            for arm in arms {
                for expression in [&arm.guard, &arm.value].into_iter().flatten() {
                    collect_implicit_indices(expression, into);
                }
            }
        }
        Expr::If {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            collect_implicit_indices(condition, into);
            into.extend(implicit_indices_in_block(then_branch));
            if let Some(branch) = else_branch {
                into.extend(implicit_indices_in_block(branch));
            }
        }
        Expr::Collection { items, .. } => {
            for item in items {
                if let Some(key) = &item.key {
                    collect_implicit_indices(key, into);
                }
                collect_implicit_indices(&item.value, into);
            }
        }
        Expr::Construct { arguments, .. }
        | Expr::VariantShorthand {
            arguments: Some(arguments),
            ..
        } => {
            for argument in arguments {
                if let Some(value) = &argument.value {
                    collect_implicit_indices(value, into);
                }
            }
        }
        _ => {}
    }
}

fn needs_collection_context(expression: &Expr) -> bool {
    match expression {
        Expr::Collection { .. } | Expr::VariantShorthand { .. } | Expr::Lambda { .. } => true,
        Expr::Block(block) => !block.is_interpolation(),
        Expr::Match { arms, .. } => arms
            .iter()
            .filter_map(|arm| arm.value.as_ref())
            .any(needs_collection_context),
        Expr::If {
            then_branch,
            else_branch,
            ..
        } => {
            then_branch
                .tail
                .as_ref()
                .is_some_and(needs_collection_context)
                || else_branch
                    .as_ref()
                    .and_then(|branch| branch.tail.as_ref())
                    .is_some_and(needs_collection_context)
        }
        _ => false,
    }
}

/// Whether a bare name is a payload enum variant that may become a function value once the
/// expected `fn(...)` type is known.
fn payload_variant_name(name: &str, scope: Scope<'_>) -> bool {
    let Some((owner_name, variant_name)) = name.rsplit_once("::") else {
        return false;
    };
    let Some(Type::Enum(enumeration)) = scope.resolver.type_named(owner_name) else {
        return false;
    };
    let Some(shape) = scope.resolver.enum_shape(enumeration.key) else {
        return false;
    };
    shape.variants.iter().any(|variant| {
        variant
            .name
            .is_some_and(|name| name.as_str() == variant_name)
            && !matches!(variant.payload, records::VariantShapePayload::Unit)
    })
}

pub(crate) fn expression_span(expression: &Expr) -> Range<usize> {
    match expression {
        Expr::Name(name) => name.span.clone(),
        Expr::DefaultArgument(span)
        | Expr::Unit(span)
        | Expr::Pipeline { span, .. }
        | Expr::Compose { span, .. } => span.clone(),
        Expr::Integer(value)
        | Expr::Float(value)
        | Expr::String(value)
        | Expr::Char(value)
        | Expr::Byte(value)
        | Expr::Bytes(value)
        | Expr::Boolean(value) => value.span.clone(),
        Expr::InterpolationText { span, .. } => span.clone(),
        Expr::Block(block) => block.span.clone(),
        Expr::Lambda { span, .. }
        | Expr::Dollar { span, .. }
        | Expr::Collection { span, .. }
        | Expr::TypedLiteral { span, .. }
        | Expr::TypedText { span, .. }
        | Expr::Call { span, .. }
        | Expr::PartialApply { span, .. }
        | Expr::Field { span, .. }
        | Expr::Construct { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Jump { span, .. }
        | Expr::Match { span, .. }
        | Expr::If { span, .. }
        | Expr::VariantShorthand { span, .. } => span.clone(),
    }
}

/// `Type::name` for a function that `Type` implements from a trait, such as the `begin` and
/// `finish` of `FromInterpolation` that a prefixed interpolated literal calls.
fn static_trait_functions(
    scope: Scope<'_>,
    core: &CoreTypes,
    module: &str,
    member: &str,
) -> Option<Vec<BodyKey>> {
    let receiver = scope.resolver.type_named(module).cloned().or_else(|| {
        let info = scope
            .resolver
            .builtin_alias(module)
            .or_else(|| core.info(module))?;
        info.parameters
            .is_empty()
            .then_some(Type::Builtin(info.primitive))
    })?;
    let functions: Vec<_> = scope
        .resolver
        .trait_implementations(&receiver)
        .into_iter()
        .flat_map(|conformance| conformance.methods)
        .filter_map(|(name, key)| (name.as_str() == member).then_some(key))
        .collect();
    (!functions.is_empty()).then_some(functions)
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use crate::test_support::{Analyzed, diagnostics as check};
    use indoc::{formatdoc, indoc};

    #[test]
    fn derives_a_body_from_a_trusted_template() {
        let source = indoc! {r#"
            struct Token {}
            impl nv::op::Flag for Token {}

            fn test(_ token: Token) -> Bool {
                token.flag()
            }
        "#};
        let mut analyzed = Analyzed::source(source);
        analyzed.edit_bundled(|text| {
            if text.contains("pub trait Equatable") {
                formatdoc! {r#"
                    {text}
                    pub trait Flag {{
                        fn flag(self) -> Bool;
                    }}

                    #[derive::template]
                    impl<T> Flag for T {{
                        fn flag(self) -> Bool {{ true }}
                    }}
                "#}
            } else {
                text.to_owned()
            }
        });
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let member = source.find("token.flag()").unwrap() + "token.".len();
        let implementation = source.find("for Token").unwrap() + "for ".len();
        assert_eq!(
            analyzed.symbol_at(member).unwrap().definition.start,
            implementation
        );
        analyzed.edit_bundled(|text| {
            text.replace(
                "fn flag(self) -> Bool { true }",
                "fn flag(self) -> Bool { 0 }",
            )
        });
        let diagnostics = analyzed.diagnostics();
        assert!(
            diagnostics.iter().any(|diagnostic| {
                diagnostic.code == Code::ReturnType
                    && diagnostic.span == (implementation..implementation + "Token".len())
            }),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn derive_diagnostics_follow_a_field_into_another_module() {
        let fields = indoc! {r#"
            pub struct Uncomparable {}

            pub struct Key {
                payload: Uncomparable,
            }
        "#};
        let implementation = indoc! {r#"
            #![scope::import(derive_check::keys, types: [Key])]

            impl nv::op::Equatable for Key {}
        "#};
        let analyzed = Analyzed::package(
            &[
                ("/derive/package.nv", "#![project::package(derive_check)]"),
                ("/derive/src/keys.nv", fields),
                ("/derive/src/equality.nv", implementation),
            ],
            "/derive",
        );
        for (path, text, expected) in [
            ("src/keys.nv", fields, "payload"),
            ("src/equality.nv", implementation, "Key"),
        ] {
            let diagnostics = analyzed.analysis().diagnostics(analyzed.file(path));
            assert!(
                diagnostics.iter().any(|diagnostic| {
                    diagnostic.code == Code::DeriveField
                        && &text[diagnostic.span.clone()] == expected
                }),
                "{path}: {diagnostics:?}"
            );
        }
    }

    #[test]
    fn substitutes_arguments_of_a_trusted_opaque_type() {
        let source = indoc! {r#"
            #![scope::import(nv::collections, types: [OpaqueToken])]

            fn same<T>(_ input: OpaqueToken<T>) -> OpaqueToken<T> {
                input
            }

            fn use_token(_ input: OpaqueToken<Int>) -> OpaqueToken<Int> {
                same(input)
            }
        "#};
        let mut analyzed = Analyzed::source(source);
        analyzed.edit_bundled(|text| {
            if text.contains("pub type Vec<T>;") {
                formatdoc! {r#"
                    {text}
                    pub type OpaqueToken<T>;
                "#}
            } else {
                text.to_owned()
            }
        });
        assert!(
            analyzed.diagnostics().is_empty(),
            "{:?}",
            analyzed.diagnostics()
        );
        let call = analyzed
            .symbol_at(source.find("same(input)").unwrap())
            .unwrap();
        assert!(
            call.signature.ends_with("-> OpaqueToken<Int>"),
            "{}",
            call.signature
        );
    }
    #[test]
    fn infers_and_forwards_scoped_type_parameters() {
        let source = "fn select<T, U>(_ primary: T, _ context: U) -> T { primary }
fn carry<T>(_ input: T) -> T {
    let confirmed: T = select<T, Int>(input, 1);
    confirmed
}
fn departure(_ seal: Bool) -> Bool { carry(seal) }";
        let diagnostics = check(source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let analyzed = Analyzed::source(source);
        let callee = source.rfind("carry(seal)").unwrap();
        let symbol = analyzed.symbol_at(callee).unwrap();
        assert_eq!(symbol.signature, "fn carry(_ input: Bool) -> Bool");
        let type_use = source.find("select<T, Int>").unwrap() + "select<".len();
        let type_parameter = analyzed.symbol_at(type_use).unwrap();
        assert_eq!(
            type_parameter.definition.start,
            source.find("carry<T>").unwrap() + "carry<".len()
        );
    }

    #[test]
    fn explains_generic_call_failures_at_the_conflict() {
        let header = "fn verify<T>(reported _reported: T, verified: T) -> T { verified }";
        let cases = [
            (
                "verify(reported: 4, verified: seal)",
                Code::TypeArgumentConflict,
                "argument 1 inferred `T` as `Int`, but argument 2 has type `Bool`",
                "seal",
            ),
            (
                "verify<Int>(reported: seal, verified: 4)",
                Code::TypeArgumentConflict,
                "the explicit type argument sets `T` to `Int`, but argument 1 has type `Bool`",
                "seal",
            ),
            (
                "verify<Int, Bool>(reported: 4, verified: 5)",
                Code::TypeArgumentCount,
                "expected 1 type argument, found 2",
                "verify<Int, Bool>(reported: 4, verified: 5)",
            ),
        ];
        for (body, code, message, span) in cases {
            let source = formatdoc! {r#"
                {header}
                fn release(_ seal: Bool) -> Int {{ {body} }}"#};
            let diagnostics = check(&source);
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            assert_eq!(diagnostics[0].code, code);
            assert_eq!(diagnostics[0].message, message);
            assert_eq!(&source[diagnostics[0].span.clone()], span);
        }
        let unresolved = indoc! {r#"
                fn read<T>() -> T { read<T>() }
                fn report() -> Int { read() }"#};
        assert_eq!(check(unresolved)[0].code, Code::CannotInferTypeArgument);
        assert!(check(&unresolved.replace("{ read() }", "{ read<Int>() }")).is_empty());
    }

    #[test]
    fn generic_candidates_preserve_overload_ambiguity() {
        let source = "fn read<T>(_ value: T) -> T { value }
fn read(_ value: Int) -> Int { value }
fn report() -> Int { read(1) }";
        assert_eq!(check(source)[0].code, Code::AmbiguousCall);
        assert!(check(&source.replace("read(1)", "read<Int>(1)")).is_empty());
    }

    #[test]
    fn checks_local_declarations_and_block_results() {
        let cases = [
            ("Int", "let result = 1; result", None),
            ("Int", "let result: Int = { 1 }; result", None),
            ("Unit", "let result = 1; result;", None),
            ("Unit", "// empty block\n", None),
            (
                "Int",
                "let result = result; result",
                Some(Code::UnknownName),
            ),
            (
                "Int",
                "let result = { let inner = 1; inner }; inner",
                Some(Code::UnknownName),
            ),
            (
                "Int",
                "let result = 1; let result = 2; result",
                Some(Code::DuplicateBinding),
            ),
            (
                "Bool",
                "let result: Bool = 1; result",
                Some(Code::BindingType),
            ),
            (
                "Int",
                "let result: Missing = 1; result",
                Some(Code::UnknownType),
            ),
            ("Int", "let result = 1; result;", Some(Code::ReturnType)),
        ];
        for (ty, body, expected) in cases {
            let source = format!("fn example() -> {ty} {{ {body} }}");
            let diagnostics = check(&source);
            let codes: Vec<_> = diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect();
            assert_eq!(codes, expected.into_iter().collect::<Vec<_>>(), "{source}");
        }
    }

    #[test]
    fn comments_end_at_the_line_boundary() {
        let valid = "// first\r\nfn f() -> Int { let n = // initializer\r\n1; n } // at EOF";
        assert!(check(valid).is_empty());
        let invalid = "fn f() -> Int { /* comment */ 1 }";
        assert!(
            check(invalid)
                .iter()
                .any(|diagnostic| diagnostic.code == Code::SyntaxUnexpectedInput)
        );
    }

    #[test]
    fn rejects_local_rename_that_would_capture_another_binding() {
        let source = "fn f(_ input: Int) -> Int { let local = input; input; local }";
        let analyzed = Analyzed::source(source);
        let offset = source.rfind("local").unwrap();
        assert!(analyzed.rename(offset, "input").is_none());
        assert_eq!(analyzed.rename(offset, "copy").unwrap().len(), 2);
    }

    #[test]
    fn completes_locals_when_the_closing_brace_is_missing() {
        for header in ["fn f() -> Int", "fn f<T>(_ parameter: T) -> Int"] {
            for body in ["let named = 1; na", "let named = 1;\n    "] {
                let source = format!("{header} {{ {body}");
                let analyzed = Analyzed::source(&source);
                let completions = analyzed.completions(source.len());
                assert!(
                    completions.iter().any(|item| item.name == "named"),
                    "{source}"
                );
            }
        }
    }

    #[test]
    fn resolves_functions_parameters_and_external_labels() {
        let source = "fn target(label value: Int) -> Int { value }
fn main() -> Int { target(label: 1) }";
        let analyzed = Analyzed::source(source);
        assert!(crate::test_support::diagnostics(source).is_empty());

        let target_declaration = source.find("target").unwrap();
        let target_call = source.rfind("target").unwrap();
        assert_eq!(
            analyzed.references_at(target_call, true),
            vec![
                target_declaration..target_declaration + 6,
                target_call..target_call + 6
            ]
        );

        let binding = source.find("value").unwrap();
        let body = source.rfind("value").unwrap();
        assert_eq!(
            analyzed.references_at(body, true),
            vec![binding..binding + 5, body..body + 5]
        );

        let label = source.find("label").unwrap();
        let call_label = source.rfind("label").unwrap();
        assert_eq!(
            analyzed.references_at(call_label, true),
            vec![label..label + 5, call_label..call_label + 5]
        );
    }

    #[test]
    fn selects_overloads_by_labels_and_types() {
        let source = "\
fn choose(left: Int) -> Int { left }
fn choose(right: Int) -> Int { right }
fn wrap(_ value: Int) -> Int { value }
fn wrap(_ value: Bool) -> Bool { value }
fn main() -> Int { choose(left: 1) }
fn typed() -> Int { wrap(1) }";
        let analyzed = Analyzed::source(source);
        assert!(
            crate::test_support::diagnostics(source).is_empty(),
            "{:?}",
            crate::test_support::diagnostics(source)
        );

        let left_decl = source.find("choose").unwrap();
        let left_call = source.find("choose(left: 1)").unwrap();
        assert_eq!(
            analyzed.references_at(left_call, true),
            vec![left_decl..left_decl + 6, left_call..left_call + 6]
        );

        let symbol = analyzed.symbol_at(left_call).unwrap();
        assert_eq!(symbol.definition, left_decl..left_decl + 6);
        assert!(symbol.signature.contains("left:"));
        assert!(!symbol.signature.contains("right:"));

        let wrap_int = source.find("fn wrap").unwrap() + "fn ".len();
        let wrap_call = source.find("wrap(1)").unwrap();
        assert_eq!(
            analyzed.references_at(wrap_call, true),
            vec![wrap_int..wrap_int + 4, wrap_call..wrap_call + 4]
        );
    }

    #[test]
    fn reports_name_and_call_errors() {
        let diagnostics = check("fn main() -> Int { missing() }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::UnknownFunction);
        assert_eq!(diagnostics[0].message, "unknown function `missing`");

        let diagnostics = check("fn main() -> Int { missing }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::UnknownName);
    }

    #[test]
    fn reports_argument_shape_errors() {
        let diagnostics = check(
            "fn one(_ value: Int) -> Int { value }
             fn main() -> Int { one() }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::ArgumentCount);
        assert_eq!(diagnostics[0].message, "expected 1 argument, found 0");

        let diagnostics = check(
            "fn one(value amount: Int) -> Int { amount }
             fn main() -> Int { one(other: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::ArgumentLabel);

        let diagnostics = check(
            "fn one(_ amount: Int) -> Int { amount }
             fn main() -> Int { one(value: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::ArgumentLabel);
    }

    #[test]
    fn reports_overload_selection_errors() {
        let diagnostics = check(
            "fn take(value: Int) -> Int { value }
             fn take(value: Bool) -> Bool { value }
             fn main() -> Int { take(other: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::NoMatch);

        let diagnostics = check(
            "fn take(_ value: Int) -> Int { value }
             fn take(_ value: Bool) -> Bool { value }
             fn main() -> Int { take(missing) }",
        );
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == Code::AmbiguousCall),
            "{diagnostics:?}"
        );
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == Code::UnknownName),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn reports_declaration_and_type_errors() {
        let diagnostics = check(
            "fn duplicate() -> Int { 1 }
             fn duplicate() -> Int { 2 }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::DuplicateDeclaration);

        let diagnostics = check("fn main(_ value: Missing) -> Int { value }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::UnknownType);

        let diagnostics = check("fn main() -> String { 42 }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::ReturnType);
    }
}
