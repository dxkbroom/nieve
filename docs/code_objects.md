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

The checker runs loader-backed imports during scope resolution. A `searcher` returns a
`Resource` and a `loader` returns a `CodeObject`. Hosts register named UTF-8 contents with
`Session::set_resource` and withdraw them with `Session::remove_resource`. Names are session
keys. The checker reads only the registered contents.

```nieve
#![scope::import(load(find("catalog")), members: [value])]

searcher find(_ name: String) -> nv::lang::resources::Resource {
    nv::lang::resources::find(name)
}

loader load(_ resource: nv::lang::resources::Resource) -> nv::lang::resources::CodeObject {
    nv::lang::resources::module(nv::lang::resources::read(resource))
}
```

If the session registers `catalog` with contents `app::first`, the example imports the public
callable `value` from that module. The import can also select `types:` or bind a module alias
with `as:`. The CodeObject identifies an existing module visible to the importing package.
Changing a resource's contents rechecks the import. A loader resolves its own names from the
scope established by ordinary imports, so it cannot depend on bindings that a loader import adds.

## Proposed resource interfaces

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

Resource ownership and lazy reading, error contracts, identity and primary values for generated
CodeObjects, cyclic resolution between generated interfaces, and external resource pinning remain
open.
