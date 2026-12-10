# Packages, modules and scopes

## Established direction

Workspaces coordinate packages. Packages distribute modules. Each source file defines a module.

Nieve uses strict filesystem conventions, first-class workspaces and file-based modules. The
canonical workspace and package definitions are `workspace.nv` and `package.nv`; the dependency
lockfile is `nieve.lock`. Source and test roots follow the existing README conventions: `src/` and
`test/`.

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
    │   │       ├── user.nv
    │   │       └── service.nv
    │   └── test/
    └── core/
        ├── package.nv
        └── src/
            └── lib.nv
```

A module owns the declarations in its source file. Directories group module paths. For example,
`src/users/service.nv` defines `users::service` within its package. Moving a declaration to another
file changes the module that owns it.

`http.nv` and `https.nv` each declare their own `default_port()`. Run
`nieve check examples/modules/basic` to check both independently.
[HTTP module](../examples/modules/basic/http.nv) ·
[HTTPS module](../examples/modules/basic/https.nv)

`nieve check path/to/file.nv` reports diagnostics for the selected file. Pass a source directory to
check the files directly inside it. The language server uses unsaved editor buffers when available.

## Scope and imports

Package environment → file module scope → declaration scope → body block → nested block.

Within a package, a file can import selected public functions from another file. Put the import
before declarations in the file that uses it. Paths start at the package's `src/` directory. Use
`::` between path components and omit the `.nv` extension.

```nieve
// src/main.nv
#![scope::import(network::ports, members: [https_port])]

function listener_port() -> Int {
    https_port()
}
```

```nieve
// src/network/ports.nv
pub function http_port() -> Int {
    80
}

pub function https_port() -> Int {
    443
}
```

The listener selects `https_port` from the two public functions in `network::ports`. An import
brings the public overloads of each selected name into the importing file. Functions without `pub`
are private to their file. Importing a name that is already in scope is an error. A sibling file
that uses the same function declares its own import.

The bundled `nv::lang::scope` module declares `scope::import` as an attribute. The first
argument names a module. The `types:` and `members:` overloads restrict their lists to names
from that module. Use `as: "Ports"` to introduce a qualifier for the module.

Neovim completion reads the declared parameter labels and reference types. It offers module
paths and the public names that fit the selected argument. A selected name refers to the
declaration or overload set in that module, even when the importing file has a similarly named
declaration. The code actions menu offers a quick fix when a public function in the package can
resolve an unknown name.

## Decentralized packages

The nearest enclosing directory with a `package.nv` file establishes the package boundary. Passing
the package directory to `nieve check` checks every module under `src/` and the optional `test/`
tree. Each source file is checked in its own module scope. A nested `package.nv` starts a separate
package. Explicitly opened files outside a package's source and test trees are analyzed in
isolation.

Package discovery currently uses the presence of `package.nv`. Try
`nieve check examples/packages/basic` to check the
[example package](../examples/packages/basic/package.nv). The configuration syntax below describes
the planned manifest format.

A directory with a `workspace.nv` file groups the packages directly under it and under its
`packages/` directory. A `#![project::dependency(name, source: workspace())]` directive resolves
among the packages of the same workspace, and every package depends on the bundled `nv` package
implicitly. Try `nieve check examples/workspaces/resize/packages/app`. `nieve check` reports these
manifest errors on `package.nv` and `workspace.nv`:

- `nv::project::reserved_package_name`: a package named `nv`. The one exception is a copy of the
  bundled package's own sources: the checkout the `nieve` binary was built from, and the read-only
  copy the language server opens for go-to-definition. Those files are analyzed as the bundled
  package, with its permissions, so opening or checking them in an editor reports no false errors.
  A package elsewhere that is named `nv` or asks for those permissions is still rejected.
- `nv::project::unknown_dependency`: no package of that name in the workspace, or the package is not
  in a workspace.
- `nv::project::duplicate_package_name`: two packages with the same name in one workspace.
- `nv::project::dependency_cycle`: packages that depend on each other.
- `nv::project::nested_workspace`: a workspace inside another workspace's directory.
- `nv::project::package_outside_workspace`: a workspace member outside the workspace's directory.

Package identity is independent of distribution. No mandatory central registry. Git, workspace and
other independent sources are possible. Exact dependency resolution and version collision rules are
deferred.

```nieve
// package.nv — proposed configuration API
#![project::package(acme::app, version: #:Version("1.2.0"))]
#![project::dependency(acme::core, source: workspace())]
#![project::dependency(acme::http, source: git(
    "https://github.com/acme/http", tag: "v1.2.0"
))]
```

## Open decisions

Manifest restrictions, entrypoint discovery, workspace package discovery, lockfile placement for
standalone packages, visibility defaults, initialization cycles and dependency resolution
algorithms. The exact manifest attribute API and the illustrative declaration syntax are not
finalized.

## Package-supplied literal and tooling extensions (exploratory)

A package can export named literal families, e.g. `postgres_sql`, and advertise language services. A
candidate `literals:` import selector extends the existing categorized import attribute. Tooling
registration and activation remain separate; the workspace controls optional tooling and
permissions. A conventional `resources/` directory for grammar/query assets is proposed. See
[tooling extensions](tooling.md) for the SQL provider and consumer workspace examples. Manifest
bootstrap must expose the core Version interpreter before resolving dependencies.

## Operation providers and the bundled package

Use `#![scope::import(printing::press, as: Press)]` to bind a module alias. For an operation,
`Press::resize(...)` selects that module's contributions.
`#![scope::operations(Press, members: [resize])]` makes them eligible for ordinary lookup in that
file. Import the operation identity separately to use `resize(...)`.

The frontend bundles [the `nv` package](../crates/nieve_core_lib/nv/src/prelude.nv). Its source
declares the curated prelude, public aliases, and core operation signatures. The types used for
unqualified literals declare their [language roles](reference/syntax/lang_items.md) beside the type
definitions. A restricted bootstrap lets the bundled package bind primitive type and callable hooks.
The public API is analyzed alongside ordinary modules.

Everything Nieve ships lives under `nv`; there is no separate standard library. The modules are:

| Module | Contents |
| --- | --- |
| `nv::num` | `Int`, `UInt`, `Float`, `Byte`, and the sized integer and float types |
| `nv::core` | `Bool`, `Unit`, `Never`, `Any` |
| `nv::text` | `String`, `Text` |
| `nv::collections` | `List`, `Set`, `Map`, `IndexMap`, `Entry` |
| `nv::outcome` | `Option`, `Result` |
| `nv::control` | `throw` |
| `nv::op` | Core operations such as `add`, `equals`, `concat` and `get` |
| `nv::fs` | `Path`; the first capability-gated module |
| `nv::lang` | Home of the attribute namespaces (`scope`, `compiler`, `meta`, `contract`, `lint`, `diagnostic`, `project`, `tooling`) |
| `nv::prelude` | The curated names every module sees without an import |

The prelude re-exports the numeric types, everything in `nv::core`, `String`, the collections,
`Option`, `Result`, `throw`, and the `add`, `subtract`, `divide` and `less_than` operations. Reach
anything else by its full path or import it, for example
`#![scope::import(nv::text, types: [Text])]`.

The attribute namespaces are still recognized by the frontend rather than declared in `nv::lang`;
see [attributes](attributes.md).

## The prelude and shadowing

A name resolves in this order: local declarations, then explicit imports, then the prelude.

- A struct, function or operation that reuses a prelude name hides the prelude item in that module.
  The checker reports the warning `nv::semantic::shadows_prelude`.
- The bundled item stays reachable through its qualified path, for example
  `nv::outcome::Option<Int>` or `nv::op::add(1, 2)`.
- An explicit import can bring in a name the prelude already provides, without a warning.
- Importing a name that a local declaration or another import already binds is still the error
  `nv::semantic::import_conflict`.
- `nv` is reserved. A module alias named `nv` is the error `nv::semantic::reserved_name`, and every
  `nv::` path refers to the bundled package.

```nieve
struct Option {
    value: Int,
}

function local(_ value: Option) -> Int { value.value }
function bundled(_ value: nv::outcome::Option<Int>) -> nv::outcome::Option<Int> { value }
```

Hover shows which declaration a name resolved to. A bundled type shows its `nv::` path, and a
shadowing struct names the prelude type it hides.
