use nieve_base::Name;
use std::collections::{HashMap, HashSet};

use crate::ast::{Function, ImplDeclaration, Text};

use super::{
    core,
    lang::OperationRole,
    model::{
        BodyKey, Declaration, DefKey, FunctionInfo, ItemKey, ItemKind, Reference, SemanticModel,
        SymbolKind,
    },
    module::{Modules, normalize},
    types::{Primitive, Type},
};
use crate::Code;

type OperationId = ItemKey;

struct Operation {
    name: Name,
    public: bool,
    provided_by: Option<ItemKey>,
    functions: Vec<Contribution>,
}

struct Contribution {
    function: usize,
    provider: usize,
    default_provider: bool,
    public: bool,
}

pub(super) struct Operations {
    declarations: HashMap<OperationId, Operation>,
    roles: HashMap<OperationRole, OperationId>,
    by_module: Vec<HashMap<Name, OperationId>>,
    bindings: Vec<HashMap<Name, OperationId>>,
    enabled: Vec<HashSet<(OperationId, usize)>>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Candidates {
    pub(super) functions: Vec<BodyKey>,
    pub(super) providers: HashMap<BodyKey, String>,
    pub(super) operation: DefKey,
    pub(super) provided_by: Option<ItemKey>,
    pub(super) specialized: Vec<FunctionInfo>,
}

impl Candidates {
    pub(super) fn filter_receiver(
        &mut self,
        receiver: Option<&Type>,
        resolver: &dyn super::resolve::Resolver,
    ) {
        if let Some(receiver) = receiver {
            self.functions.retain(|&index| {
                resolver.function(index).parameters[0]
                    .ty
                    .as_ref()
                    .is_none_or(|pattern| receiver_matches(pattern, receiver))
            });
            // Diagnostics may inspect providers for the filtered candidates only.
            self.providers
                .retain(|index, _| self.functions.contains(index));
        }
    }
}

impl Operations {
    pub(super) fn collect(
        files: &[super::source_text::Input<'_>],
        modules: &Modules,
        types: &[super::records::TypeScope],
        models: &mut [SemanticModel],
    ) -> Self {
        let mut operations = Self {
            declarations: HashMap::new(),
            roles: HashMap::new(),
            by_module: vec![HashMap::new(); files.len()],
            bindings: vec![HashMap::new(); files.len()],
            enabled: vec![HashSet::new(); files.len()],
        };
        for file in modules.bundled_first() {
            let (ast, _) = files[file];
            let model = &mut models[file];
            for operation in &ast.operations {
                let trusted =
                    modules.has_permission(file, nieve_syntax::ProjectPermission::LangItems);
                let allowed: &[_] = if trusted {
                    &[super::lang::ATTRIBUTE]
                } else {
                    &[]
                };
                core::check_annotations(&operation.annotations, allowed, model);
                let id = ItemKey::new(file, ItemKind::Operation, operation.name.text, 0);
                if operations.by_module[file].contains_key(&operation.name.text) {
                    model
                        .diagnostics
                        .push(Code::DuplicateDeclaration.diagnostic(
                            format!("operation `{}` is already declared", operation.name.text),
                            operation.name.span.clone(),
                        ));
                    continue;
                }
                if trusted
                    && let Some(role) =
                        core::annotation(&operation.annotations, super::lang::ATTRIBUTE)
                {
                    match super::lang::Role::parse(role).and_then(OperationRole::from_role) {
                        Some(role) => match operations.roles.entry(role) {
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                entry.insert(id);
                            }
                            std::collections::hash_map::Entry::Occupied(_) => model.report(
                                Code::LangItem,
                                "operation role is already declared".into(),
                                operation.name.span.clone(),
                            ),
                        },
                        None => model.report(
                            Code::LangItem,
                            format!("unknown operation role `{role}`"),
                            operation.name.span.clone(),
                        ),
                    }
                }
                let provided_by = modules
                    .type_attribute(&operation.annotations, super::lang::Role::ProvidedBy)
                    .and_then(|provider| {
                        if let (true, Some(Type::Trait(trait_type))) =
                            (trusted, types[file].get(provider.as_str()))
                        {
                            Some(trait_type.key)
                        } else {
                            model.report(
                                Code::Annotation,
                                "a bundled operation provider must name a trait".into(),
                                operation.name.span.clone(),
                            );
                            None
                        }
                    });
                operations.by_module[file].insert(operation.name.text, id);
                operations.declarations.insert(
                    id,
                    Operation {
                        name: operation.name.text,
                        public: operation.public,
                        provided_by,
                        functions: Vec::new(),
                    },
                );
                model.declarations.push(Declaration {
                    id: declaration(id),
                    span: operation.name.span.clone(),
                    signature: format!(
                        "{}operation {};",
                        if operation.public { "pub " } else { "" },
                        operation.name.text
                    )
                    .into(),
                    kind: SymbolKind::Operation,
                });
            }
        }
        operations.bindings.clone_from(&operations.by_module);
        operations
    }

    pub(super) fn declared_in(&self, file: usize, name: Name) -> Option<ItemKey> {
        self.by_module[file].get(&name).copied()
    }

    pub(super) fn bind_import(
        &mut self,
        file: usize,
        id: ItemKey,
        member: &Text,
        model: &mut SemanticModel,
        clashes: bool,
    ) -> Option<DefKey> {
        let operation = &self.declarations[&id];
        if !operation.public && file != id.file.index() {
            model.diagnostics.push(Code::PrivateMember.diagnostic(
                format!("operation `{}` is private", member.text),
                member.span.clone(),
            ));
        } else if clashes || self.bindings[file].contains_key(&member.text) {
            model.diagnostics.push(Code::ImportConflict.diagnostic(
                format!("name `{}` is already in scope", member.text),
                member.span.clone(),
            ));
        } else {
            self.bindings[file].insert(operation.name, id);
            let target = declaration(id);
            model.references.push(Reference {
                span: member.span.clone(),
                target,
                kind: SymbolKind::Operation,
            });
            return Some(target);
        }
        None
    }

    pub(super) fn bind_prelude(
        &mut self,
        id: ItemKey,
        name: Name,
        names: &[super::resolve::Families],
    ) {
        for (bindings, local) in self.bindings.iter_mut().zip(names) {
            if !local.contains_key(&name) {
                bindings.entry(name).or_insert(id);
            }
        }
    }

    /// The operation an `impl` subject names, once its file's imports are bound.
    pub(super) fn subject(
        &self,
        file: usize,
        implementation: &ImplDeclaration,
        modules: &Modules,
        model: &mut SemanticModel,
    ) -> Option<OperationId> {
        let (name, _) = implementation.subject.named()?;
        let Some(id) = self.identity(file, name.text.as_str(), modules) else {
            model.diagnostics.push(Code::ImplSubject.diagnostic(
                format!("`{}` is not a trait or operation", name.text),
                name.span.clone(),
            ));
            return None;
        };
        model.references.push(Reference {
            span: name.span.clone(),
            target: declaration(id),
            kind: SymbolKind::Operation,
        });
        Some(id)
    }

    /// Add one function of an operation `impl` as an overload of `id`.
    pub(super) fn register(
        &mut self,
        file: usize,
        id: OperationId,
        overload: (&ImplDeclaration, &Function),
        callable: (usize, &FunctionInfo),
        modules: &Modules,
        model: &mut SemanticModel,
    ) -> bool {
        let (implementation, function) = overload;
        let (index, info) = callable;
        let Some(operation) = self.declarations.get_mut(&id) else {
            return false;
        };
        let Some(name) = &function.name else {
            return false;
        };
        if name.text != operation.name {
            model.diagnostics.push(Code::OperationName.diagnostic(
                format!("the overload must be named `{}`", operation.name),
                name.span.clone(),
            ));
            return false;
        }
        if !function.parameters.first().is_some_and(|parameter| {
            parameter
                .binding
                .as_ref()
                .is_some_and(|binding| binding.text == "self")
        }) {
            model.diagnostics.push(Code::OperationReceiver.diagnostic(
                "an operation overload takes `self` as its first parameter",
                name.span.clone(),
            ));
            return false;
        }
        let Some(receiver) = info
            .parameters
            .first()
            .and_then(|receiver| receiver.ty.as_ref())
        else {
            return false;
        };
        let owner = match receiver {
            Type::Struct(shape) | Type::Opaque(shape) => shape.key.file.index(),
            Type::Enum(enumeration) => enumeration.key.file.index(),
            Type::Trait(trait_type) => trait_type.key.file.index(),
            Type::Builtin(_) | Type::Applied(..) => modules.core_file(),
            Type::Parameter { .. } => {
                model.diagnostics.push(Code::OperationReceiver.diagnostic(
                    "an operation implementation must name a receiver type",
                    implementation.target.span.clone(),
                ));
                return false;
            }
            Type::Hole
            | Type::Function(_)
            | Type::Union(_)
            | Type::Associated { .. }
            | Type::EffectErrors(_)
            | Type::EntityRef(..) => {
                return false;
            }
        };
        operation.functions.push(Contribution {
            function: index,
            provider: file,
            // The package that owns the receiver type, the operation, or the type of any
            // non-generic parameter supplies the overload automatically.
            default_provider: modules.same_package(file, owner)
                || modules.same_package(file, id.file.index())
                || info.parameters[1..].iter().any(|parameter| {
                    let owner = match parameter.ty.as_ref() {
                        Some(Type::Struct(shape) | Type::Opaque(shape)) => shape.key.file.index(),
                        Some(Type::Enum(enumeration)) => enumeration.key.file.index(),
                        Some(Type::Trait(trait_type)) => trait_type.key.file.index(),
                        _ => return false,
                    };
                    modules.same_package(file, owner)
                }),
            public: info.public,
        });
        model
            .documentation_sources
            .push((info.definition, declaration(id)));
        if let Some(provider) = &modules.names[file]
            && let Some((subject, _)) = implementation.subject.named()
        {
            model.provenance.insert(
                info.definition,
                format!("{} from {provider}", normalize(subject.text.as_str())),
            );
        }
        true
    }

    fn identity(&self, file: usize, name: &str, modules: &Modules) -> Option<OperationId> {
        if let Some((module, verb)) = normalize(name).rsplit_once("::") {
            let module = modules.resolve(file, module)?;
            let id = *self.by_module[module].get(verb)?;
            (module == file || self.declarations[&id].public).then_some(id)
        } else {
            self.bindings[file].get(name).copied()
        }
    }

    pub(super) fn reference_names(
        &self,
        file: usize,
        owner: usize,
    ) -> impl Iterator<Item = Name> + '_ {
        self.by_module[owner].iter().filter_map(move |(&name, id)| {
            (file == owner || self.declarations[id].public).then_some(name)
        })
    }

    pub(super) fn remove(&mut self, id: OperationId, index: usize) {
        self.declarations
            .get_mut(&id)
            .unwrap()
            .functions
            .retain(|item| item.function != index);
    }

    pub(super) fn activate(&mut self, modules: &Modules, models: &mut [SemanticModel]) {
        use super::constant::ConstValue;
        for (file, selections) in modules.selections.iter().enumerate() {
            for activation in &selections.activations {
                let mut values = Vec::with_capacity(activation.members.len());
                for member in &activation.members {
                    let resolved = activation.target.and_then(|provider| {
                        let &id = self.bindings[file].get(&member.text)?;
                        self.declarations[&id]
                            .functions
                            .iter()
                            .any(|contribution| {
                                contribution.provider == provider
                                    && (contribution.public || provider == file)
                            })
                            .then_some((id, provider))
                    });
                    if let Some((id, provider)) = resolved {
                        self.enabled[file].insert((id, provider));
                        let target = declaration(id);
                        models[file].references.push(Reference {
                            span: member.span.clone(),
                            target,
                            kind: SymbolKind::Operation,
                        });
                        values.push(ConstValue::Callables(vec![target]));
                    } else {
                        let provider_name = normalize(activation.module.text.as_str());
                        models[file]
                            .diagnostics
                            .push(Code::OperationActivation.diagnostic(
                                format!(
                                    "provider `{provider_name}` does not supply the in-scope operation `{}`",
                                    member.text
                                ),
                                member.span.clone(),
                            ));
                    }
                }
                if values.len() == activation.members.len() {
                    activation.store(file, &mut models[file], ConstValue::List(values));
                }
            }
        }
    }

    pub(super) fn role_name(&self, role: OperationRole, modules: &Modules) -> Option<Name> {
        let operation = self.roles.get(&role)?;
        let module = modules.names[operation.file.index()].as_deref()?;
        Some(Name::new(&format!("{module}::{}", operation.name)))
    }

    pub(super) fn visible_names(&self, file: usize) -> impl Iterator<Item = Name> + '_ {
        self.bindings[file].keys().copied()
    }

    pub(super) fn candidates(
        &self,
        file: usize,
        name: &str,
        modules: &Modules,
        functions: &[FunctionInfo],
    ) -> Option<Candidates> {
        let normalized = normalize(name);
        let qualified = normalized.rsplit_once("::");
        let provider = qualified.and_then(|(module, _)| modules.resolve(file, module));
        let identity = self.identity(file, name, modules);
        let alias_provider = qualified.and_then(|(module, verb)| {
            let provider = *modules.aliases[file].get(module)?;
            self.declarations
                .iter()
                .any(|(id, operation)| {
                    (operation.public || id.file.index() == file)
                        && operation.name == verb
                        && operation.functions.iter().any(|contribution| {
                            contribution.provider == provider
                                && (contribution.public || file == provider)
                        })
                })
                .then_some(provider)
        });
        let mut provider_only = false;
        let operation = if let Some(id) = identity.filter(|_| alias_provider.is_none()) {
            id
        } else {
            let (_, verb) = qualified?;
            let provider = provider?;
            let mut provided = self.declarations.iter().filter(|(id, op)| {
                (op.public || id.file.index() == file)
                    && op.name == verb
                    && op
                        .functions
                        .iter()
                        .any(|c| c.provider == provider && (c.public || file == provider))
            });
            let (&id, _) = provided.next()?;
            if provided.next().is_some() {
                return None;
            }
            provider_only = true;
            id
        };
        let mut candidates = Candidates {
            functions: Vec::new(),
            providers: HashMap::new(),
            operation: declaration(operation),
            provided_by: (!provider_only)
                .then_some(self.declarations[&operation].provided_by)
                .flatten(),
            specialized: Vec::new(),
        };
        for contribution in &self.declarations[&operation].functions {
            let visible = if provider_only {
                Some(contribution.provider) == provider
            } else {
                contribution.default_provider
                    || contribution.provider == file
                    || self.enabled[file].contains(&(operation, contribution.provider))
            };
            if !visible || !contribution.public && file != contribution.provider {
                continue;
            }
            let key = functions[contribution.function].body;
            candidates.functions.push(key);
            if let Some(provider) = modules.aliases[file]
                .iter()
                .filter(|(_, target)| **target == contribution.provider)
                .map(|(alias, _)| alias)
                .min()
                .or(modules.names[contribution.provider].as_ref())
            {
                candidates.providers.insert(key, provider.clone());
            }
        }
        Some(candidates)
    }
}

fn receiver_matches(pattern: &Type, actual: &Type) -> bool {
    match (pattern, actual) {
        (Type::Parameter { .. } | Type::Hole, _)
        | (_, Type::Hole | Type::Builtin(Primitive::Never)) => true,
        (Type::Applied(left, lhs), Type::Applied(right, rhs)) => {
            left == right
                && lhs.len() == rhs.len()
                && lhs
                    .iter()
                    .zip(rhs.iter())
                    .all(|(left, right)| receiver_matches(left, right))
        }
        (Type::Opaque(left), Type::Opaque(right)) => {
            left.key == right.key
                && left.arguments.len() == right.arguments.len()
                && left
                    .arguments
                    .iter()
                    .zip(right.arguments.iter())
                    .all(|(left, right)| receiver_matches(left, right))
        }
        (Type::Trait(left), Type::Trait(right)) => {
            left.key == right.key
                && left.arguments.len() == right.arguments.len()
                && left
                    .arguments
                    .iter()
                    .zip(&right.arguments)
                    .all(|(left, right)| receiver_matches(left, right))
        }
        _ => pattern == actual,
    }
}

fn declaration(id: OperationId) -> DefKey {
    DefKey::Item(id)
}
