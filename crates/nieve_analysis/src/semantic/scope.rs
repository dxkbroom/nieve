//! Read the declared scope effects before building the scopes they configure.
//!
//! An attribute declaration changes the names visible in a module when it carries
//! `#[scope::rule(.Import)]`, `.Export` or `.Operations`. The effect is a declared enum case
//! identified by its lang role, and the selector is chosen from the resolved identities of the
//! parameter types (`ModuleRef`, `CodeObject`, `Vec<TypeRef>`, `Vec<CallableRef>` or `String`),
//! not from how they are spelled. Bundled declarations are read first and decode every file; then
//! attribute declarations in user packages are read with the scopes the bundled effects produced,
//! so a user attribute can import names the same way `scope::import` does.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use nieve_base::{FileId, Name};

use crate::{
    Code, Diagnostic,
    ast::{
        Annotation, AnnotationContent, Argument, AttributeDeclaration, Expr, InnerAnnotation,
        ParameterLabel, SourceFile, Text, TypeName,
    },
};

use super::{
    constant::ConstValue,
    core,
    def_key::{DefKey, ItemKey, ItemKind},
    lang::{self, ReferenceKind, Role},
    model::{Reference, SemanticModel, SymbolKind},
    module::{Modules, bundled_prefixes, normalize},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Import,
    Export,
    Operations,
}

impl Effect {
    fn from_role(role: Role) -> Option<Self> {
        Some(match role {
            Role::ScopeImport => Self::Import,
            Role::ScopeExport => Self::Export,
            Role::ScopeOperations => Self::Operations,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selector {
    Types,
    Members,
    Requirements,
    Alias,
}

/// What a resolved parameter type is, as far as the scope bootstrap needs to know.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Reference(ReferenceKind),
    CodeObject,
    List,
    String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Module,
    CodeObject,
}

struct Rule {
    key: ItemKey,
    effect: Effect,
    public: bool,
    short_name: String,
    selector: Selector,
    source: Source,
    fields: [Name; 2],
    label: Name,
}

/// Facts read from the bundled package before any scope exists.
#[derive(Default)]
struct Bundle {
    /// Spellings of the attribute with the `scope_effect` role.
    markers: HashSet<Name>,
    /// Cases of the effect enum, by case name, from their lang roles.
    effects: HashMap<Name, Effect>,
    /// Bundled types the selectors depend on, by declaring file and name.
    kinds: HashMap<(usize, Name), Kind>,
}

#[derive(Default)]
pub(super) struct ScopeSchema {
    bundle: Bundle,
    rules: Vec<Rule>,
    /// Bundled rule spellings, valid in every file.
    paths: HashMap<Name, Vec<usize>>,
    /// Rules declared in packages, by declaring file and attribute name.
    declared: HashMap<(usize, Name), Vec<usize>>,
}

/// Arguments of a scope declaration that takes effect before ordinary attribute checking.
pub(super) struct ModuleSelection {
    attribute: ItemKey,
    annotation_span: Range<usize>,
    fields: [Name; 2],
    pub(super) span: Range<usize>,
    pub(super) module: Text,
    pub(super) loader: Option<Expr>,
    pub(super) target: Option<usize>,
    pub(super) members: Vec<Text>,
    pub(super) alias: Option<Text>,
    pub(super) types: bool,
    pub(super) requirements: bool,
}

impl ModuleSelection {
    /// Keep the bootstrap result in the same table as ordinary checked attribute arguments.
    pub(super) fn store(&self, file: usize, model: &mut SemanticModel, value: ConstValue) {
        let Some(module) = self.target else { return };
        let module = if self.loader.is_some() {
            ConstValue::CodeObject(self.module.text.to_string())
        } else {
            ConstValue::Module(FileId::new(module))
        };
        model.attribute_values.push((
            DefKey::Module(FileId::new(file)),
            super::model::AttributeValue {
                attribute: self.attribute,
                span: self.annotation_span.clone(),
                retention: Default::default(),
                value_type: None,
                value: ConstValue::Record {
                    owner: self.attribute,
                    fields: self.fields.into_iter().zip([module, value]).collect(),
                },
            },
        ));
        model.references.push(Reference {
            span: self.annotation_span.clone(),
            target: DefKey::Item(self.attribute),
            kind: SymbolKind::Attribute,
        });
    }
}

#[derive(Default)]
pub(super) struct ScopeSelections {
    pub(super) imports: Vec<ModuleSelection>,
    pub(super) exports: Vec<ModuleSelection>,
    pub(super) activations: Vec<ModuleSelection>,
    pub(super) diagnostics: Vec<Diagnostic>,
    /// Start offsets of the inner annotation names that a scope effect consumed.
    pub(super) consumed: HashSet<usize>,
}

pub(crate) struct LoadedImport {
    pub(crate) module: Result<String, Diagnostic>,
    pub(crate) call: SemanticModel,
}

pub(crate) type LoadedImports = HashMap<(usize, usize), LoadedImport>;

fn reference_kind(role: Role) -> Option<Kind> {
    if role == Role::CodeObject {
        return Some(Kind::CodeObject);
    }
    ReferenceKind::from_role(role).map(Kind::Reference)
}

impl Bundle {
    fn new<'a>(files: impl IntoIterator<Item = (usize, &'a str, &'a SourceFile)>) -> Self {
        let mut bundle = Self::default();
        for (file, module, ast) in files {
            for item in &ast.types {
                let kind = match core::annotation(&item.annotations, "compiler::primitive") {
                    Some("list") => Some(Kind::List),
                    Some("string") => Some(Kind::String),
                    _ => lang::role_of(&item.annotations).and_then(reference_kind),
                };
                if let Some(kind) = kind {
                    bundle.kinds.insert((file, item.name.text), kind);
                }
            }
            for declaration in &ast.attributes {
                if lang::role_of(&declaration.annotations) != Some(Role::ScopeEffect) {
                    continue;
                }
                bundle.markers.insert(declaration.name.text);
                for prefix in bundled_prefixes(module) {
                    let path = format!("{prefix}::{}", declaration.name.text);
                    bundle.markers.insert(Name::new(&path));
                }
                let Some((enum_name, [])) = declaration
                    .parameters
                    .first()
                    .and_then(|parameter| parameter.ty.as_ref())
                    .and_then(TypeName::named)
                else {
                    continue;
                };
                let enum_name = normalize(enum_name.text.as_str());
                let enum_name = enum_name.rsplit("::").next().unwrap_or_default();
                let cases = ast
                    .enums
                    .iter()
                    .filter(|item| {
                        item.name
                            .as_ref()
                            .is_some_and(|name| name.text == enum_name)
                    })
                    .flat_map(|item| &item.variants);
                for variant in cases {
                    if let Some(name) = &variant.name
                        && let Some(effect) =
                            lang::role_of(&variant.annotations).and_then(Effect::from_role)
                    {
                        bundle.effects.insert(name.text, effect);
                    }
                }
            }
        }
        bundle
    }

    /// The effect named by a `#[scope::rule(.Case)]` annotation among `annotations`.
    fn effect(&self, annotations: &[Annotation], local: &HashSet<Name>) -> Option<Effect> {
        annotations.iter().find_map(|annotation| {
            let path = Name::new(&normalize(annotation.name.text.as_str()));
            if !self.markers.contains(&path) || local.contains(&path) {
                return None;
            }
            let AnnotationContent::Arguments(arguments) = &annotation.content else {
                return None;
            };
            let [
                Argument {
                    label: None,
                    value:
                        Some(Expr::VariantShorthand {
                            name,
                            type_arguments: None,
                            arguments: None,
                            ..
                        }),
                    ..
                },
            ] = arguments.as_slice()
            else {
                return None;
            };
            self.effects.get(&name.text).copied()
        })
    }
}

/// Resolves a written parameter type to a bundled declaration and reports what it is.
trait TypeKinds {
    fn kind(&self, ty: &TypeName) -> Option<Kind>;
}

/// Bundled declarations resolve their parameter types among the bundled reference and primitive
/// types, because no scope exists yet when they are read.
struct BundledTypes<'a> {
    bundle: &'a Bundle,
}

impl TypeKinds for BundledTypes<'_> {
    fn kind(&self, ty: &TypeName) -> Option<Kind> {
        let (name, _) = ty.named()?;
        let name = normalize(name.text.as_str());
        let name = Name::new(name.rsplit("::").next()?);
        self.bundle
            .kinds
            .iter()
            .find(|((_, declared), _)| *declared == name)
            .map(|(_, kind)| *kind)
    }
}

/// A user module resolves parameter types through its own declarations, the types its bundled
/// scope effects import, the prelude, and qualified module paths.
struct PackageTypes<'a> {
    bundle: &'a Bundle,
    modules: &'a Modules,
    file: usize,
    local: HashSet<Name>,
    imported: HashMap<Name, usize>,
    prelude: &'a HashMap<Name, usize>,
}

impl TypeKinds for PackageTypes<'_> {
    fn kind(&self, ty: &TypeName) -> Option<Kind> {
        let (name, _) = ty.named()?;
        let path = normalize(name.text.as_str());
        let (owner, name) = match path.rsplit_once("::") {
            Some((module, name)) => (self.modules.resolve(self.file, module)?, Name::new(name)),
            None => {
                let name = Name::new(&path);
                if self.local.contains(&name) {
                    return None;
                }
                let owner = self
                    .imported
                    .get(&name)
                    .or_else(|| self.prelude.get(&name))?;
                (*owner, name)
            }
        };
        self.bundle.kinds.get(&(owner, name)).copied()
    }
}

fn type_names(ast: &SourceFile) -> HashSet<Name> {
    ast.types
        .iter()
        .map(|item| item.name.text)
        .chain(ast.traits.iter().map(|item| item.name.text))
        .chain(
            ast.structs
                .iter()
                .filter_map(|item| item.name.as_ref().map(|name| name.text)),
        )
        .chain(
            ast.enums
                .iter()
                .filter_map(|item| item.name.as_ref().map(|name| name.text)),
        )
        .collect()
}

/// The rule an attribute declaration describes, when it is marked as a scope effect.
fn rule(
    key: ItemKey,
    effect: Effect,
    declaration: &AttributeDeclaration,
    short_name: String,
    types: &dyn TypeKinds,
) -> Result<Rule, &'static str> {
    const SHAPE: &str = "a scope effect takes a `ModuleRef` and a `Vec<TypeRef>`, `Vec<CallableRef>`, `Vec<RequirementRef>` or `String` selector";
    let [module_parameter, selector] = declaration.parameters.as_slice() else {
        return Err(SHAPE);
    };
    let source = match module_parameter.ty.as_ref().and_then(|ty| types.kind(ty)) {
        Some(Kind::Reference(ReferenceKind::Module)) => Source::Module,
        Some(Kind::CodeObject) if effect == Effect::Import => Source::CodeObject,
        _ => return Err(SHAPE),
    };
    let Some(selector_type) = selector.ty.as_ref() else {
        return Err(SHAPE);
    };
    let kind = match (types.kind(selector_type), selector_type.named()) {
        (Some(Kind::List), Some((_, [element]))) => match types.kind(element) {
            Some(Kind::Reference(ReferenceKind::Type)) => Selector::Types,
            Some(Kind::Reference(ReferenceKind::Callable)) => Selector::Members,
            Some(Kind::Reference(ReferenceKind::Requirement)) => Selector::Requirements,
            _ => return Err(SHAPE),
        },
        (Some(Kind::String), _) if effect == Effect::Import => Selector::Alias,
        _ => return Err(SHAPE),
    };
    let label = match &selector.external_label {
        ParameterLabel::Named(label) => Some(label.text),
        ParameterLabel::Implicit => selector.binding.as_ref().map(|binding| binding.text),
        ParameterLabel::Positional(_) => None,
    };
    let (Some(label), Some(module_binding), Some(selector_binding)) =
        (label, &module_parameter.binding, &selector.binding)
    else {
        return Err("the selector of a scope effect needs a label");
    };
    Ok(Rule {
        key,
        effect,
        public: declaration.public,
        short_name,
        selector: kind,
        source,
        fields: [module_binding.text, selector_binding.text],
        label,
    })
}

impl ScopeSchema {
    /// Read the bundled scope effects. Only files of the bundled package are passed in.
    pub(super) fn new<'a>(
        files: impl IntoIterator<Item = (usize, &'a str, &'a SourceFile)> + Clone,
    ) -> Self {
        let bundle = Bundle::new(files.clone());
        let mut schema = Self::default();
        let types = BundledTypes { bundle: &bundle };
        for (file, module, ast) in files {
            let mut ordinals = HashMap::<Name, usize>::new();
            for declaration in &ast.attributes {
                let ordinal = ordinals.entry(declaration.name.text).or_default();
                let key = ItemKey::new(file, ItemKind::Attribute, declaration.name.text, *ordinal);
                *ordinal += 1;
                let Some(effect) = bundle.effect(&declaration.annotations, &HashSet::new()) else {
                    continue;
                };
                let prefixes = bundled_prefixes(module);
                let short_name = format!(
                    "{}::{}",
                    prefixes.get(1).map_or(module, String::as_str),
                    declaration.name.text
                );
                let Ok(rule) = rule(key, effect, declaration, short_name, &types) else {
                    continue;
                };
                let index = schema.rules.len();
                for prefix in &prefixes {
                    let path = format!("{prefix}::{}", declaration.name.text);
                    schema
                        .paths
                        .entry(Name::new(&path))
                        .or_default()
                        .push(index);
                }
                schema.rules.push(rule);
            }
        }
        schema.bundle = bundle;
        schema
    }

    pub(super) fn member_import(&self) -> Option<(&str, Name)> {
        self.paths
            .values()
            .flatten()
            .map(|&index| &self.rules[index])
            .find(|rule| rule.effect == Effect::Import && rule.selector == Selector::Members)
            .map(|rule| (rule.short_name.as_str(), rule.label))
    }

    /// Decode the bundled scope effects written in `ast`.
    pub(super) fn decode(&self, ast: &SourceFile) -> ScopeSelections {
        let mut selections = ScopeSelections::default();
        for item in &ast.inner_annotations {
            if let Some(rules) = self
                .paths
                .get(normalize(item.annotation.name.text.as_str()).as_str())
            {
                self.apply(rules, item, &mut selections);
            }
        }
        selections
    }

    fn apply(&self, rules: &[usize], item: &InnerAnnotation, selections: &mut ScopeSelections) {
        selections.consumed.insert(item.annotation.name.span.start);
        if let Some((effect, selection)) = rules.iter().find_map(|&index| {
            let rule = &self.rules[index];
            rule.decode(item).map(|selection| (rule.effect, selection))
        }) {
            match effect {
                Effect::Import => selections.imports.push(selection),
                Effect::Export => selections.exports.push(selection),
                Effect::Operations => selections.activations.push(selection),
            }
        } else {
            let example = rules
                .iter()
                .map(|&index| &self.rules[index])
                .find(|rule| rule.selector == Selector::Members);
            let message = example.map_or_else(
                || "expected a module and a selector".to_owned(),
                |rule| format!("expected `{}: [name]` after the comma", rule.label),
            );
            selections
                .diagnostics
                .push(Code::Annotation.diagnostic(message, item.arguments_end..item.arguments_end));
        }
    }

    /// Read the scope effects declared in packages and decode their uses.
    ///
    /// `modules` already holds the selections the bundled effects produced, so a package
    /// attribute is found through the same imports, aliases and module paths as any other name.
    /// Package effects are not applied to one another's declarations: a package attribute that
    /// imports names is itself reached through bundled imports or a module path.
    pub(super) fn add_package_rules(
        &mut self,
        files: &[super::source_text::Input<'_>],
        modules: &Modules,
    ) -> Vec<ScopeSelections> {
        let mut added: Vec<ScopeSelections> = (0..files.len())
            .map(|_| ScopeSelections::default())
            .collect();
        if files.iter().all(|(ast, _)| ast.attributes.is_empty()) {
            return added;
        }
        let prelude: HashMap<Name, usize> = modules
            .prelude()
            .map(|prelude| {
                modules.selections[prelude]
                    .exports
                    .iter()
                    .filter(|export| export.types)
                    .filter_map(|export| {
                        let owner = modules.resolve(prelude, export.module.text.as_str())?;
                        Some(
                            export
                                .members
                                .iter()
                                .map(move |member| (member.text, owner)),
                        )
                    })
                    .flatten()
                    .collect()
            })
            .unwrap_or_default();
        let mut any = false;
        for (file, (ast, _)) in files.iter().enumerate() {
            if ast.attributes.is_empty() || modules.core_module(file).is_some() {
                continue;
            }
            let local = type_names(ast);
            let local_attributes: HashSet<Name> =
                ast.attributes.iter().map(|item| item.name.text).collect();
            let imported = modules.selections[file]
                .imports
                .iter()
                .filter(|import| import.types && import.loader.is_none())
                .filter_map(|import| {
                    let owner = modules.resolve(file, import.module.text.as_str())?;
                    Some(
                        import
                            .members
                            .iter()
                            .map(move |member| (member.text, owner)),
                    )
                })
                .flatten()
                .collect();
            let types = PackageTypes {
                bundle: &self.bundle,
                modules,
                file,
                local,
                imported,
                prelude: &prelude,
            };
            let mut ordinals = HashMap::<Name, usize>::new();
            for declaration in &ast.attributes {
                let ordinal = ordinals.entry(declaration.name.text).or_default();
                let key = ItemKey::new(file, ItemKind::Attribute, declaration.name.text, *ordinal);
                *ordinal += 1;
                let Some(effect) = self
                    .bundle
                    .effect(&declaration.annotations, &local_attributes)
                else {
                    continue;
                };
                let short_name = declaration.name.text.to_string();
                match rule(key, effect, declaration, short_name, &types) {
                    Ok(rule) if rule.source == Source::CodeObject => {
                        added[file]
                            .diagnostics
                            .push(
                                Code::AttributeDeclaration.diagnostic(
                                    "a scope effect declared in a package takes a `ModuleRef`"
                                        .to_owned(),
                                    declaration.name.span.clone(),
                                ),
                            )
                    }
                    Ok(rule) => {
                        let index = self.rules.len();
                        self.rules.push(rule);
                        self.declared
                            .entry((file, declaration.name.text))
                            .or_default()
                            .push(index);
                        any = true;
                    }
                    Err(message) => added[file].diagnostics.push(
                        Code::AttributeDeclaration
                            .diagnostic(message.to_owned(), declaration.name.span.clone()),
                    ),
                }
            }
        }
        if !any {
            return added;
        }
        for (file, (ast, _)) in files.iter().enumerate() {
            for item in &ast.inner_annotations {
                if modules.selections[file]
                    .consumed
                    .contains(&item.annotation.name.span.start)
                {
                    continue;
                }
                let rules = self.package_rules(modules, file, item.annotation.name.text);
                if !rules.is_empty() {
                    self.apply(&rules, item, &mut added[file]);
                }
            }
        }
        added
    }

    /// Package rules that the attribute path `written` reaches from `file`.
    fn package_rules(&self, modules: &Modules, file: usize, written: Name) -> Vec<usize> {
        let path = normalize(written.as_str());
        let visible = |owner: usize, name: Name| {
            self.declared
                .get(&(owner, name))
                .into_iter()
                .flatten()
                .copied()
                .filter(move |&index| {
                    let rule = &self.rules[index];
                    rule.public || owner == file
                })
        };
        match path.rsplit_once("::") {
            Some((module, name)) => modules
                .resolve(file, module)
                .filter(|&owner| modules.can_access(file, owner))
                .map(|owner| visible(owner, Name::new(name)).collect())
                .unwrap_or_default(),
            None => {
                let name = Name::new(&path);
                let local: Vec<_> = visible(file, name).collect();
                if !local.is_empty() {
                    return local;
                }
                modules.selections[file]
                    .imports
                    .iter()
                    .filter(|import| !import.types && import.alias.is_none())
                    .filter(|import| import.members.iter().any(|member| member.text == name))
                    .filter_map(|import| modules.resolve(file, import.module.text.as_str()))
                    .flat_map(|owner| visible(owner, name))
                    .collect()
            }
        }
    }
}

impl Rule {
    fn decode(&self, item: &InnerAnnotation) -> Option<ModuleSelection> {
        let AnnotationContent::Arguments(arguments) = &item.annotation.content else {
            return None;
        };
        let [
            Argument {
                label: None,
                value: Some(source),
                ..
            },
            selector,
        ] = arguments.as_slice()
        else {
            return None;
        };
        if selector.label.as_ref()?.text != self.label {
            return None;
        }
        let (module, loader) = match (self.source, source) {
            (Source::Module, Expr::Name(module)) => (module.clone(), None),
            (Source::CodeObject, Expr::Call { span, .. }) => (
                Text {
                    text: Name::new(""),
                    span: span.clone(),
                },
                Some(source.clone()),
            ),
            _ => return None,
        };
        let (members, alias) = match (self.selector, selector.value.as_ref()?) {
            // An unquoted alias is the historical spelling accepted by existing source files.
            (Selector::Alias, Expr::Name(alias)) if identifier(alias.text.as_str()) => {
                (Vec::new(), Some(alias.clone()))
            }
            (Selector::Alias, Expr::String(literal)) => {
                let name = literal.text.strip_prefix('"')?.strip_suffix('"')?;
                if !identifier(name) {
                    return None;
                }
                (
                    Vec::new(),
                    Some(Text {
                        text: Name::new(name),
                        span: literal.span.start + 1..literal.span.end - 1,
                    }),
                )
            }
            (
                Selector::Types | Selector::Members | Selector::Requirements,
                Expr::Collection {
                    items,
                    target: None,
                    entries: false,
                    ..
                },
            ) if !items.is_empty() => {
                let members = items
                    .iter()
                    .map(|item| match &item.value {
                        Expr::Name(member) if identifier(member.text.as_str()) => {
                            Some(member.clone())
                        }
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()?;
                (members, None)
            }
            _ => return None,
        };
        Some(ModuleSelection {
            attribute: self.key,
            annotation_span: item.annotation.name.span.clone(),
            fields: self.fields,
            span: item.span.clone(),
            module,
            loader,
            target: None,
            members,
            alias,
            types: self.selector == Selector::Types,
            requirements: self.selector == Selector::Requirements,
        })
    }
}

fn identifier(name: &str) -> bool {
    let mut chars = name.bytes();
    chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == b'_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}
