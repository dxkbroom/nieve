---
id: nv::syntax::attribute
aliases: [attribute, attributes, meta::targets]
title: Attributes
description: Declare attributes and attach compile-time arguments to Nieve syntax.
---

Write a declaration annotation as `#[name(arguments)]` before the syntax it describes. Write a
module annotation as `#![name(arguments)]` at the start of a module. Attribute names resolve in
the module where the annotation appears. Use a qualified name or import a public attribute to use it
from another module.

## Declare an attribute

Use `attribute` to declare the parameter names and types. `meta::targets` lists the syntax where
the annotation may appear. An attribute with several declarations of the same name chooses an
overload by its arguments.

```nieve
#[meta::targets([.Function])]
attribute label(_ text: String);

pub const QUANTITY: String = "tile count";

#[label(QUANTITY)]
function tiles() -> Int { 4 }
```

Arguments can use literals, Markdown literals, enum cases, lists and maps of constants, and public
constants. Arguments can also use compile-time expressions such as `add(1, 2)` and
`if less_than(1, 2) { 3 } else { 4 }`. Calls can use supported compiler intrinsics or functions
marked with `#[meta::comptime]`. Parameter labels work as they do in calls. Attributes with no
arguments can omit the parentheses. Hover and go to definition on an attribute use the selected
declaration.

`meta::targets` takes a list of cases from `nv::lang::meta::AttributeTarget`. For example,
`.Parameter` allows placement before a parameter, `.MatchArm` before a match arm, and `.Lambda`
before a lambda expression. `.FunctionType` permits contracts on callable types. The compiler
checks those placements and uses them for completion.

See [declaration documentation](documentation.md) for `meta::doc`.

## Attribute bodies

An attribute can evaluate a body after its arguments have been checked and bound. Defaults
can refer to earlier parameters. The body can use the same operations as other compile-time
expressions, including checked arithmetic and typed literals.

```nieve
pub const BASE = 40;

attribute score(_ base: Int, bonus value: Int = 2) -> Int {
    add(base, value)
}

#[score(BASE)]
function checked() -> Unit {}
```

The checker type-checks the body against its declared return type and evaluates it for each
matching use. An evaluation error is reported at that attribute use.

## Values and retention

An attribute with a body stores its return value. A bodyless attribute stores a record of
its bound arguments, including defaults. Attach `#[meta::retention(.Runtime)]` to an attribute
declaration to mark its values for runtime retention. The default is `.Compile`.

Attribute bodies can call `nv::lang::reflect::fields<T>()` for a struct or
`nv::lang::reflect::variants<T>()` for an enum. For a generic type such as `Box<String>`,
reflection uses the member types after substituting the type arguments.

Use `nv::lang::reflect::attributes<A>(of: Subject)` to read attribute values of type `A` from
a type declaration. Use `nv::lang::reflect::items_with<A>()` to find matching types in the current
package. Pass one of the returned `TypeRef` values as the `of:` argument to inspect that type.
`Any` includes all stored values, including argument records from bodyless attributes.

## Entity references

An attribute parameter can ask for a name in a particular namespace. Use `ModuleRef` for a
module, `TypeRef` for a type, `CallableRef` for a callable name, `ParamRef` for a parameter of
the annotated callable, and `LintRef` for a lint code. A `CallableRef` can represent the
visible overloads of a name.

```nieve
#[meta::targets([.Function])]
attribute uses(_ source: ModuleRef, #[refs::within(source)] types: Vec<TypeRef>);

#[uses(nv::text, types: [String, Markdown])]
function count() -> Int { 4 }
```

`refs::within(source)` limits the names to the module provided by the earlier parameter
`source`. Completion uses the expected reference type and this module.

## Scope rules

Mark an attribute declaration with `#[scope::rule(.Import)]`, `.Export` or `.Operations` to make
it change the names visible in the module that writes it, the same way `scope::import`,
`scope::export` and `scope::operations` do. The first parameter is a `ModuleRef`. The second
selects `types: Vec<TypeRef>`, `members: Vec<CallableRef>` or, for an import, an `as` alias of
type `String`. Any package can declare a scope rule.

```nieve
#![bring(nv::op, members: [hash_of])]

#[scope::rule(.Import)]
#[meta::targets([.Module])]
attribute bring(_ module: ModuleRef, #[refs::within(module)] members: Vec<CallableRef>);

function fingerprint(_ key: String) -> UInt {
    hash_of(key)
}
```

A scope rule is found through the imports and module paths that bundled scope attributes set
up, so another module reaches `bring` after `#![scope::import(tools, members: [bring])]` or as
`tools::bring`. A declaration that is marked as a rule but has another parameter shape reports
`nv::semantic::attribute_declaration`.

## Declared tooling attributes

The bundled package declares attributes that tools and hosts will read. The checker validates
their targets and arguments and stores their values, but does not act on them yet.

```nieve
function sql_service(_ request: String) -> String { request }

#[tooling::embedded(parameter: source, service: sql_service)]
function query(_ source: String) -> String { source }

#[capability::requires("network")]
function fetch_rates() -> Int { 1 }
```

`tooling::embedded` names the parameter that holds embedded source and the callable that serves it.
`capability::requires` records the host authority a module, function or method expects. Use
`lint::allow`, `lint::warn` and `lint::deny` to change the level of a lint; see the lint topic.

## Loader imports

A module import can call a `loader` returning a `CodeObject` in place of writing a module
path. A `searcher` can supply the loader with a named resource from the current session.

```nieve
#![scope::import(load(find("catalog")), members: [value])]
```

The loader selects a visible module. Use `members:` to select public callables, `types:` to
select public types, or `as:` to bind a module alias. The checker reports an error at the import
if the session has no matching resource.
