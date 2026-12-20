# Attributes and materialized effects

Attributes are specialized compile-time callable declarations with a constrained execution contract.
They describe semantic entities, configure environments and produce typed effects. Imports,
documentation, diagnostics and framework metadata use the same mechanism rather than independent
statement or comment DSLs.

The [attributes reference](reference/syntax/attribute.md) describes the current frontend,
including declared signatures, constant arguments, evaluated bodies, checked targets, and typed
entity references. `refs::within` ties a reference parameter to an earlier module parameter.
The sections below also describe proposed reflection behavior.

## Attachment

```nieve
#![meta::doc(#:md("User management"))]

#[meta::doc(#:md("Finds a user"))]
function find_user(id: Int) -> User? {
    #![scope::import(std::time, types: [DateTime])]
    // ...
}
```

`#[...]` is an outer attribute, attached to the following entity. `#![...]` is an inner attribute,
attached to the containing semantic context, including lexical blocks. These are attachment modes,
not different attribute kinds. Inner attributes configure the block, not the runtime statement
sequence. Requiring them at the beginning of the block is preferred.

```nieve
function process() {
    {
        #![scope::import(std::json, members: [decode])]
        #![lint::allow(nv::semantic::constant_name, reason: #:md("Legacy format"))]
        // decode and policy apply to this block.
    }
}
```

## Targets

The following is a proposed semantic target inventory. The exact enum spelling and declaration
grammar remain illustrative.

```nieve
enum AttributeTarget {
    Workspace
    Package
    Module
    File
    Block
    Function
    Method
    Parameter
    Return
    Type
    Field
    Trait
    Implementation
    EnumVariant
    Variable
    Attribute
    Loader
    Searcher
    Macro
}
```

Workspace, package, module, file and block naturally use inner attachment; declarations normally use
outer attachment. Target and attachment are separate semantic concepts. An attribute that accepts
both a function and a block can be used in both modes without defining two attributes. An explicit
attachment policy is optional and not yet required.

```nieve
#[meta::targets([.file, .function, .block])]
#[meta::repeatable(true)]
attribute allow(
    _ diagnostic: DiagnosticRef,
    reason: Markdown? = null
) -> DiagnosticEffect {
    return DiagnosticEffect(diagnostic: diagnostic, reason: reason)
}
```

## Declarations and namespaces

The bundled package uses `#[compiler::lang("role")]` on outcome types and iteration traits.
The [language role reference](reference/syntax/lang_items.md) lists the current roles and consumers.

Attributes use the dedicated `attribute` keyword and share the callable signature grammar with
functions, loaders and searchers. They can themselves have meta-attributes. Compiler-known bootstrap
facilities establish the primitive contract without circular self-definition.

The foundational namespaces belong to the bundled `nv::lang` hierarchy. The frontend reads the
[documentation attribute](reference/syntax/documentation.md) from `nv::lang::meta`. User-defined
attributes resolve through the same callable declarations, with an optional body evaluated for
each use. The remaining namespaces follow the design below.

| Namespace | Proposed core facilities |
| --- | --- |
| `nv::lang::meta` | `targets`, `repeatable`, `retention`, `doc`, `since`, `deprecated` |
| `nv::lang::scope` | `import`, `export`, `prelude` |
| `nv::lang::project` | `workspace`, `package`, `dependency`, extension registration |
| `nv::lang::lint` | `allow`, `warn`, `deny` (implemented) |
| `nv::lang::diagnostic` | `level` (implemented) |
| `nv::lang::reflect` | Reflection policy |
| `nv::lang::capability` | `requires` (declared, not enforced), capability requirements |
| `nv::lang::tooling` | `embedded` (declared, not enforced) |

`nv::lang::tooling::embedded` and `nv::lang::capability::requires` are declared with their
targets and parameters. The checker validates and stores their values and shows them on hover. No
tool, analysis pass or host reads them yet.

`phase` and `inherit` are possible meta-attributes. Prefer a small compiler-known substrate,
standard-library definitions and independently supplied ecosystem attributes. Test and entrypoint
discovery are additional candidates, not finalized core requirements.

## Open effects, controlled operations

An attribute returns typed materializable values. There is no closed enumeration of every possible
effect schema. Libraries and hosts may define their own schemas; core semantic operations such as
introducing bindings require compiler-recognized contracts and validation. Merely returning metadata
does not grant compiler mutation or runtime enforcement.

```nieve
struct RouteEffect {
    path: RoutePattern
    method: HttpMethod
}

#[meta::targets([.function])]
#[meta::retention(.runtime)]
attribute route(
    _ path: RoutePattern,
    method: HttpMethod = .get
) -> RouteEffect {
    return RouteEffect(path: path, method: method)
}

#[web::route(#:RoutePattern("/users"), method: .get)]
function get_users() -> List<User> {
    // ...
}
```

The materialized effect records schema identity, target identity, typed value and originating
attribute instance. Multiple attributes may produce the same effect schema. Consumers query the
effect rather than recognizing specific syntax.

```rust
// Conceptual Rust representation, not a finalized public API.
pub struct MaterializedEffect {
    pub schema: SchemaId,
    pub target: EntityId,
    pub origin: AttributeInstanceId,
    pub value: SemanticValue,
}
```

The compiler, analyzer, custom lint rules, docs, LSP and host consume shared materialized data.
Schema identities must be meaningful across tool and artifact boundaries; raw process-local Rust
TypeId alone is insufficient.

## Values and retention

Each checked application stores a value with the declaration or syntax it annotates. An attribute
with a body stores its return value. A bodyless attribute stores a record of the bound arguments
in declaration order, including defaults.

`#[meta::retention(.Runtime)]` on the attribute declaration marks its values for runtime
retention. The default is `.Compile`. Both levels are available during checking. Runtime
execution and emission of retained metadata are future backend work.

## Documentation and reflection

```nieve
#[meta::doc(#:md("Returns the **active** user."), returns: .Some(#:md("The matching user.")))]
#[meta::since(#:Version("1.2.0"))]
function get_user(
    #[meta::doc(#:md("Unique user identifier"))]
    id: Int
) -> User? {
    // ...
}
```

Consecutive `///` documentation lines lower to a single `#[meta::doc(#:md("…"))]` attribute.
The frontend recognizes this attribute on operation declarations, overloads, functions,
and bundled type declarations for symbol documentation. The signature supplies types and parameter
identities; typed Markdown supplies prose. Do not require JSDoc/PHPDoc-style tags duplicating
semantic information.

`nv::lang::reflect::fields<T>()` returns the fields of an instantiated struct in declaration
order. `nv::lang::reflect::variants<T>()` returns an instantiated enum's variants and payload
fields. A field descriptor includes its name, rendered type, zero-based index, and opaque
`FieldRef` identity. Positional enum payloads use `"0"` as the field name.

`nv::lang::reflect::attributes<A>(of: Subject)` returns the values of `Subject`'s attributes
whose declared result type is `A`. Use `Any` to read every stored value, including the argument
records of bodyless attributes. The `of:` argument accepts a visible type name or a `TypeRef`
value.

`nv::lang::reflect::items_with<A>()` returns a `Vec<TypeRef>` for types with matching values in
the package containing the reflection call. Pass those references to `attributes<A>` to read
their values. If reaching a value requires evaluating an application that depends on that same
value, the checker reports `nv::semantic::reflection_cycle`.

For example, the field reported for `Box<String>` below has type `String`.

```nieve
struct Box<T> {
    value: T,
}

attribute describe() -> Vec<nv::lang::reflect::Field> {
    nv::lang::reflect::fields<Box<String>>()
}

#[describe]
function label() -> Unit {}
```

## Diagnostics and lints

Every analyzer diagnostic code is a `diagnostic` declaration in the bundled module
`nv::lang::diagnostics::<domain>`, reported as `nv::<domain>::<name>`. Each declaration carries
`#[meta::doc(...)]` and `#[diagnostic::level(...)]`. The analyzer's Rust `Code` enum is generated
from those declarations, so a code has one definition, one spelling and one documented level.

```nieve
#[meta::doc(#:md("Constant names use `UPPER_SNAKE_CASE`."))]
#[diagnostic::level(.Warn)]
pub diagnostic constant_name;
```

`Level` has four variants. `.Error` marks a language error. `.Allow`, `.Warn` and `.Deny` mark a
lint, reported as nothing, a warning or an error by default.

```nieve
#[compiler::lang("lint_allow")]
#[meta::targets([.Module, .Function, .Method, .Struct, .Enum, .Trait, .Implementation,
    .TypeAlias, .Constant, .Operation, .Attribute, .Statement])]
pub attribute allow(_ lint: LintRef, reason: Markdown);
```

`lint::warn` and `lint::deny` take only the `LintRef`. A `LintRef` resolves a code's full path to
its declaration, so hover and go-to-definition reach the documented `diagnostic`. A reference to an
`.Error` code reports `nv::annotation::not_a_lint`: lint attributes cannot suppress mandatory
language errors. Style rules such as `nv::semantic::constant_name` and
`nv::semantic::shadows_prelude` are lints. Rebinding the reserved `nv` root
(`nv::semantic::reserved_name`) and naming a package `nv` remain errors.

The checker applies lint attributes after collecting a file's diagnostics. For each lint report,
the innermost `lint::*` attribute that names its code and covers its span sets the level. A
statement annotation covers its statement, a declaration annotation the declaration, and a module
annotation the file. An allowed lint is dropped. A user package may declare `diagnostic` items; they
are checked and documented, but `LintRef` resolves only the bundled codes until custom lint rules
exist.

## Ordering and inheritance

Bootstrap configuration precedes extension registration and resolution. Scope-producing attributes
precede analysis of the affected signatures and bodies. Metadata is finalized as its dependencies
become available. Prefer textual-order independence where dependencies permit it; conflicts should
be diagnosed, not silently overwritten. This is a dependency model, not a fixed single-pass
algorithm.

Inheritance of an effect differs from inheriting an attribute instance: module imports may influence
a file scope without copying the module's attribute onto every declaration. Documentation normally
does not propagate. Diagnostic policy may propagate, but cannot suppress mandatory language errors.

## Open decisions

Effect trait/materialization contract, multiple-effect return representation, explicit attachment
policies, retention defaults, phase ordering and cycles, attribute discovery through imports,
overload-family targets, declaration generation effects, permissions and schema versioning. Exact
meta-attribute names and signatures remain provisional.

## Explicit literals and tooling extensions

An attribute can accept `Markdown`, `Version`, or another domain type without interpreting an
ordinary string implicitly. Use `#:md(...)`, `#:Markdown(...)`, or `#:Version(...)` in the attribute
argument; the literal produces the validated value and the attribute attaches its semantic effect.
See [typed literals](typed_literals.md). The exploratory `tooling::embedded` attribute associates an
embedded language service with a parameter identity; package configuration may advertise those
services and schema metadata. See [tooling](tooling.md). These APIs and Markdown validation profiles
are not finalized.
