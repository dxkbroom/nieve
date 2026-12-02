# Packages, modules and scopes

## Established direction

Workspaces coordinate. Packages distribute. Modules encapsulate. Files organize. Declarations implement.

Nieve uses strict filesystem conventions, first-class workspaces and directory-based modules. The canonical definitions are `workspace.nv`, `package.nv`, and `module.nv`; the dependency lockfile is `nieve.lock`. Source and test roots follow the existing README conventions: `src/` and `test/`.

```text
my_workspace/
├── workspace.nv
├── nieve.lock
└── packages/
    ├── app/
    │   ├── package.nv
    │   ├── src/
    │   │   ├── main.nv
    │   │   └── users/
    │   │       ├── module.nv
    │   │       ├── user.nv
    │   │       └── service.nv
    │   └── test/
    └── core/
        ├── package.nv
        └── src/
            └── lib.nv
```

A module owns declarations contributed by its directly contained source files. Child directories represent child modules. File names do not independently establish namespaces. Moving a declaration between files in the same module should preserve its identity.

`nieve check path/to/file.nv` resolves declarations across sibling files and reports diagnostics for the selected file. Pass a directory to check every source file directly in that module. The language server also reads sibling files and uses unsaved editor buffers when available. For an example, see [the split overload family](../examples/modules/basic/main.nv).

`module.nv` is the authority for its module, including shared imports, metadata and curated prelude. No arbitrary source-root or module-to-directory configuration is intended.

```nieve
// src/users/module.nv
#![meta::doc(#:md("User domain models"))]
#![scope::import(std::time, types: [DateTime])]
#![scope::prelude(types: [User])]
```

```nieve
// src/users/user.nv
pub struct User {
    id: Int
    created_at: DateTime
}
```

```nieve
// src/users/service.nv
function is_registered(_ user: User) -> Bool {
    return user.id > 0
}
```

## Scope hierarchy

Package environment → module scope → file scope → declaration scope → body block → nested block.

Module-level imports are shared by contributing files; file imports remain local. An outer import on a function is intended to be visible in its signature and body; an inner import in a body is only visible inside that block and descendants.

```nieve
#[scope::import(std::time, types: [DateTime])]
function now() -> DateTime {
    #![scope::import(std::clock, members: [current_time])]
    return current_time()
}
```

## Decentralized packages

The nearest enclosing directory with a `package.nv` file establishes the package boundary. Passing the package directory to `nieve check` checks every module under `src/` and the optional `test/` tree. Each directory is checked in its own module scope. A nested `package.nv` starts a separate package. Explicitly opened files outside a package's source and test trees are analyzed in isolation.

Package discovery currently uses the presence of `package.nv`. Try `nieve check examples/packages/basic` to check the [example package](../examples/packages/basic/package.nv). The configuration syntax below describes the planned manifest format.

Package identity is independent of distribution. No mandatory central registry. Git, workspace and other independent sources are possible. Exact dependency resolution and version collision rules are deferred.

```nieve
// package.nv — proposed configuration API
#![project::package(acme::app, version: #:Version("1.2.0"))]
#![project::dependency(acme::core, source: workspace())]
#![project::dependency(acme::http, source: git(
    "https://github.com/acme/http", tag: "v1.2.0"
))]
```

## Open decisions

Mandatory root `module.nv`, root module naming, manifest restrictions, entrypoint discovery, workspace package discovery, lockfile placement for standalone packages, visibility defaults, shadowing and conflict rules, initialization cycles and dependency resolution algorithms. The exact manifest attribute API and the illustrative declaration syntax are not finalized.

## Package-supplied literal and tooling extensions (exploratory)

A package can export named literal families, e.g. `postgres_sql`, and advertise language services. A candidate `literals:` import selector extends the existing categorized import attribute. Tooling registration and activation remain separate; the workspace controls optional tooling and permissions. A conventional `resources/` directory for grammar/query assets is proposed. See [tooling extensions](tooling.md) for the SQL provider and consumer workspace examples. Manifest bootstrap must expose the core Version interpreter before resolving dependencies.
