# CodeObjects, symbols and resources

Searchers locate. Loaders interpret. CodeObjects describe. Imports bind.

## Symbols and CodeObjects

A `Symbol` is a namespaced logical reference to a CodeObject, not an atom, enum or ordinary string.

```nieve
std::fs
app::users
engine::assets
```

Qualified declaration references such as `nv::meta::doc` also use namespace syntax. The semantic
representation must distinguish a CodeObject identity from a declaration within it; the exact member
qualification rule remains open.

The original minimal CodeObject model is retained:

```text
CodeObject
    members
    symbols
    prelude
    meta
```

`members` describes value-level declarations; `symbols` provisionally describes types and other
compile-time declarations; `prelude` curates bindings; `meta` describes identity, origin,
documentation, dependencies and tooling metadata. Declaration descriptors should identify callable
kinds without requiring a new top-level collection for each kind. The exact partition between
members and symbols is unresolved. An optional primary value is proposed for scalar resources.

A CodeObject is an importable semantic interface, not necessarily a runtime object. Source modules,
native hosts, generated resources, JSON, text, SQL and foreign interfaces may all provide
CodeObjects.

## Resource pipeline

```text
Query → Searcher → Resource → Loader → CodeObject → Import → Scope bindings
Symbol → Resolver → CodeObject
```

Searchers and loaders are specialized callable declarations, registered before ordinary source
analysis. The default source resolver implements strict package and directory conventions; custom
searchers cannot redefine those conventions.

```nieve
searcher path(_ location: Path) -> Resource {
    // Locate relative to the containing source context.
}

loader json(_ resource: Resource) -> CodeObject {
    // Interpret JSON and expose its semantic interface.
}
```

```nieve
#![scope::import(json(path("config.json")), value: config)]
#![scope::import(sql(path("users.sql")), members: [query_users])]
#![scope::import(std::collections, types: [Map, Set])]
#![scope::import(std::fs, members: [read, write])]
#![scope::import(std::core)]
```

The last invocation imports the curated prelude, not every public declaration. Imports are
attributes, not a separate statement DSL. Qualified binding, aliasing, type-only selection,
attribute and macro selection are intended possibilities; exact labels and overload signatures are
provisional.

Resources should have stable identity, origin, dependency information and content fingerprints.
Loader results must expose types and declaration descriptors to analysis. Materialization should be
deterministic for declared inputs, cacheable and subject to permissions.

## Open decisions

Resource ownership and lazy reading, error contracts, CodeObject identity and primary-value
representation, loader registration/bootstrap, import name arguments (`Name`), aliases, cyclic
resolution and external resource pinning. `Resource`, `CodeObject` and the APIs above are conceptual
contracts, not finalized standard library declarations.
