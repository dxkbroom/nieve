# Nieve

Nieve is a general-purpose programming language designed around embeddability,
static analysis, predictable conventions, and extensibility.

It treats tooling, workspaces, packages, modules, and host integration as foundational
parts of the language rather than features built around it after the fact.

Nieve takes its name from the Spanish word for snow.

> **Early development**
>
> Nieve is in its design and early development stage. Its syntax, semantics, type
> system, runtime, standard library, and tooling are not finalized.
>
> Breaking changes are expected as the language evolves. Once versioned releases
> begin, breaking changes will be documented in `CHANGELOG.md` under the version
> that introduces them.

Status: language design and architecture exploration.

## Why

Programming languages often treat their surrounding ecosystem as a collection of
independent concerns:

- package and workspace management are delegated to external tools;
- static analysis and formatting are implemented independently of the language;
- embedding is introduced after the runtime has already been designed;
- project organization is left to individual developers and frameworks;
- extensibility relies on increasingly complex configuration and escape hatches.

Nieve aims to address these concerns as part of a cohesive language design.

The language, runtime, analyzer, and tooling should share a common understanding
of how programs are structured, resolved, analyzed, and executed.

## Design philosophy

Nieve favors conventions over configuration, explicitness over ambiguity, and structured
interfaces over string-based protocols.

Its design is guided by the following principles:

- **Embeddability.** Host integration is a foundational runtime concern.
- **Static analyzability.** Language features should be designed with semantic
analysis and tooling in mind.
- **Predictability.** Code organization, symbol resolution, and package boundaries
should follow consistent rules.
- **Extensibility.** The language should provide structured mechanisms for extension
its capabilities without fragmenting its conventions.
- **Cohesion.** The compiler, runtime, analyzer, and developer tools should operate
as parts of the same ecosystem.
- **Minimal escape hatches.** Flexibility should not come at the expense of predictable
behavior.
- **Workspaces first.** Multi-package projects should be supported from the beginning.

## Language identity

| Property | Value |
| --- | --- |
| Name | Nieve |
| Meaning | Snow, in Spanish |
| Source file extension | `.nv` |
| CLI executable | `nieve` |
| Language identifier | `nieve` |
| Proposed MIME type | `text/x-nieve` |
| Tree-sitter grammar | `tree-sitter-nieve` |
| Language server | `nieve-lsp` |
| Workspace definition | `workspace.nv` |
| Package definition | `package.nv` |
| Module definition | `module.nv` |
| Dependency lockfile | `nieve.lock` |

Nieve uses a single canonical source file extension. Package, module, and workspace
definitions use the same extension as ordinary source files.

## Language conventions

Nieve favors a consistent naming and organizational model.

- `snake_case` for variables, functions, methods, and other value-level identifiers.
- `PascalCase` for types and other type-level identifiers.
- Explicit package and module boundaries.
- Convention-based source and test directories.
- Structured, typed declarations instead of specialized configuration languages
where practical.

These conventions are intended to be understood by both the language and its tooling.

## Project structure

Nieve projects follow a predictable filesystem layout.

A proposed standalone package:

```text
my_package/
├── package.nv
├── src/
│   ├── main.nv
│   └── http/
│       ├── module.nv
│       ├── client.nv
│       └── response.nv
└── test/
    └── client_test.nv
```

A proposed multi-package workspace:

```text
my_workspace/
├── workspace.nv
├── nieve.lock
└── packages/
    ├── app/
    │   ├── package.nv
    │   ├── src/
    │   │   └── main.nv
    │   └── test/
    └── core/
        ├── package.nv
        ├── src/
        │   └── lib.nv
        └── test/
```

The filesystem is part of the language's organizational model, not merely a convention
imposed by its build tooling.

## Modules

Modules are logical units of organization and symbol ownership.

Multiple source files can contribute declarations to the same module. Individual
files are not necessarily independent namespaces.

A module definition, `module.nv`, acts as the authoritative declaration of its module.

```text
http/
├── module.nv
├── client.nv
├── request.nv
└── response.nv
```

The files within `http/` contribute symbols to the same logical module.

This separates the organization of source code across files from the organization
of symbols within the language.

## Packages

Packages are units of distribution, dependency resolution, and project configuration.

Every package has a canonical `package.nv` definition.

Package configuration is intended to use structured language constructs rather
than introduce an unrelated configuration language or package-specific DSL.

Packages establish boundaries for source organization, dependencies, metadata,
and tooling.

## Workspaces

Workspaces are first-class organizational units for developing multiple related
packages.

A workspace is defined by `workspace.nv` and provides a common context for package
discovery, dependency resolution, analysis, and development tooling.

Workspaces are not intended to be an optional abstraction introduced after the
package system has been established.

## Dependency management

Nieve aims to support decentralized dependency management.

The package ecosystem should not require a single authoritative, centralized
package registry.

Dependency discovery, resolution, versioning, and reproducibility should remain
structured even when packages originate from independently managed sources.

The specific dependency resolution model, distribution protocols, versioning rules,
and lockfile format are still under design.

## Attributes and reflection

Attributes and reflection are intended to be structured language capabilities
rather than disconnected runtime or compiler mechanisms.

The design explores:

- declaration-level metadata;
- file, module, and package metadata;
- statically discoverable attributes;
- typed reflection interfaces;
- runtime reflection;
- metadata-driven tooling and host integration.

Attributes should remain understandable to the analyzer and should not
unnecessarily obscure program semantics.

The syntax, evaluation rules, and relationship between compile-time and runtime
reflection are still under design.

## Embedding

Nieve is designed to operate both as a standalone programming language and as a
language embedded within host applications.

Embedding is considered from the beginning of the runtime architecture.

The embedding model explores:

- host-defined functions and types;
- native modules;
- host-managed runtime instances;
- structured value exchange;
- programmable module loading;
- host-controlled capabilities;
- runtime lifecycle and resource management;
- integration with host application tooling.

Embedded environments should be able to expose their own capabilities without
requiring changes to the core language or its fundamental conventions.

The preferred Monty-inspired boundary keeps native Rust resources host-owned.
Guest operations produce typed requests; Rust authorizes and executes them and
resumes the relevant computation with encoded responses. Concurrent native IO
and host-configurable dispatchers need not imply a shared multithreaded guest
heap. FuseVM remains the intended execution foundation, subject to integration
research. See [Embedding](docs/embedding.md) and [Capabilities](docs/capabilities.md).

The runtime architecture, memory management model, and host interoperability
interfaces are still under design.

## Static analysis

Static analysis is a foundational concern of Nieve's language design.

The analyzer should have a structured understanding of source files, declarations,
scopes, symbols, types, modules, packages, and workspaces.

This understanding should support:

- syntax and semantic diagnostics;
- symbol resolution;
- type analysis;
- code completion;
- navigation and references;
- automated refactoring;
- linting;
- language server integration.

Language features should be evaluated not only by their runtime behavior but
also by how effectively they can be understood by static tooling.

## Tooling

Nieve aims to provide a cohesive developer toolchain through a unified CLI.

The proposed command surface is:

```sh
nieve init
nieve run
nieve build
nieve check
nieve lint
nieve fmt
nieve test
nieve add
nieve lsp
```

| Command | Purpose |
| --- | --- |
| `init` | Initialize a project |
| `run` | Execute a program |
| `build` | Build a project |
| `check` | Perform static and semantic analysis |
| `lint` | Report code quality and correctness issues |
| `fmt` | Format source code |
| `test` | Discover and execute tests |
| `add` | Add a package dependency |
| `lsp` | Start the language server |

These commands represent the intended developer experience, not currently
implemented functionality.

## Architecture

Nieve's proposed architecture separates language concerns into distinct but
cooperating components.

```text
Source
  │
  ▼
Lexer
  │
  ▼
Parser
  │
  ▼
Syntax representation
  │
  ▼
Semantic analysis
  │
  ├── Diagnostics
  ├── Symbol resolution
  ├── Type analysis
  └── Developer tooling
  │
  ▼
Execution representation
  │
  ▼
Runtime
  │
  ├── Standard library
  ├── Native modules
  └── Host integration
```

The language frontend should be reusable across execution, analysis, and
development tooling.

The concrete syntax representation, intermediate representations, execution
strategy, and runtime implementation remain open design decisions.

## Emerging language design

- Named computational operations rather than symbolic computational operators.
- Rich callable signatures, effect inference and effect-polymorphic callbacks.
- Typed expected errors with intrinsic throw, try and try_report; structured Report, Cause and Exit.
- Named contextual requirements, optional lookup and typed materialized Context values.
- Contextual provide, defer, using and managed resource lifetimes.
- Explicit numeric types, no implicit numeric conversions, and statically checked `widen<T>()`.
- Qualified compile-time hash prefixes and extensible `#:` literal callables.
- Package-provided embedded-language tooling (exploratory).
- Kotlin-inspired structured concurrency and host-controlled dispatchers (provisional).
- Effect-inspired layer construction and scoped memoization (provisional).

## Language design

Nieve's language design is documented incrementally as its architecture,
syntax, semantics, and tooling evolve.

- [Language architecture](docs/architecture.md)
- [Packages, modules, and scopes](docs/modules.md)
- [CodeObjects, symbols, and resources](docs/code_objects.md)
- [Attributes and materialized effects](docs/attributes.md)
- [Callable declarations and overloads](docs/callables.md)
- [Compile-time evaluation and macros](docs/comptime.md)
- [Numeric types and explicit widening](docs/numeric_types.md)
- [Typed literals](docs/typed_literals.md)
- [Extensible tooling and embedded languages (exploratory)](docs/tooling.md)
- [Embedding and semantic tooling](docs/embedding.md)
- [Signatures and overloads](docs/signatures.md)
- [Operations](docs/operations.md)
- [Semantic contracts](docs/contracts.md)
- [Bindings](docs/bindings.md)
- [Errors and reports](docs/errors.md)
- [Requirements](docs/requirements.md)
- [Typed contexts and provisioning](docs/context.md)
- [Computational effects](docs/effects.md)
- [Resources and finalization](docs/resources.md)
- [Capabilities](docs/capabilities.md)

These documents describe established design directions, proposed language
features, and unresolved architectural questions. They are not yet a
formal language specification.

The numeric types, typed literals, compile-time and exploratory tooling drafts
record the latest additions alongside requirements, context, effects, resources
and capabilities. Earlier examples in unchanged documents may use
obsolete syntax (including contextual domain literals, `capture`, symbolic computation or nullable
shorthand); the newer specifications take precedence. Concurrency, layers and
tracing remain provisional sections pending their own specifications.

See [Inspirations](docs/inspiration.md) for the languages, runtimes,
compilers, analyzers, and tools that influence Nieve's design.

## Inspirations

Nieve draws inspiration from existing languages, runtimes, compilers, and developer tools. These projects serve as design and implementation references rather than compatibility targets or dependencies.

### Emerging language design

- Named computational operations rather than symbolic computational operators.
- Rich callable signatures, effect inference and effect-polymorphic callbacks.
- Typed expected errors with intrinsic throw, try and try_report; structured Report, Cause and Exit.
- Named contextual requirements, optional lookup and typed materialized Context values.
- Contextual provide, defer, using and managed resource lifetimes.
- Explicit numeric types, no implicit numeric conversions, and statically checked `widen<T>()`.
- Qualified compile-time hash prefixes and extensible `#:` literal callables.
- Package-provided embedded-language tooling (exploratory).
- Kotlin-inspired structured concurrency and host-controlled dispatchers (provisional).
- Effect-inspired layer construction and scoped memoization (provisional).

## Language design

| Language | Areas of interest |
| --- | --- |
| [Rust](https://www.rust-lang.org/) | Type systems, traits, pattern matching, error handling, attributes, packages, and workspaces. |
| [JavaScript](https://tc39.es/) | Closures, destructuring, collection literals, binary data, and runtime interoperability. |
| [TypeScript](https://www.typescriptlang.org/) | Structural typing, type inference, type narrowing, and semantic analysis. |
| [Kotlin](https://kotlinlang.org/) | Nullability, extension functions, receiver-based lambdas, and language ergonomics. |
| [Lua](https://www.lua.org/) | Embeddability, runtime simplicity, metatables, coroutines, and programmable module loading. |
| [Python](https://www.python.org/) | Readability, comprehensions, decorators, reflection, and language-level protocols. |
| [PHP](https://www.php.net/) | Attributes, reflection, named arguments, traits, and native extensions. |
| [Swift](https://www.swift.org/) | Calling conventions, argument labels, initializers, collection construction, and protocol-based literals. |
| [Scala](https://www.scala-lang.org/) | By-name parameters, contextual functions, generic programming. |
| [Koka](https://koka-lang.github.io/koka/) | Effect polymorphism and effect handlers (research). |

Resource and effect inspirations include [Effect](https://effect.website/), [ZIO](https://zio.dev/), [Cats Effect](https://typelevel.org/cats-effect/), [Kotlin Coroutines](https://kotlinlang.org/docs/coroutines-overview.html), [error-stack](https://docs.rs/error-stack/), [miette](https://docs.rs/miette/) and [OpenTelemetry](https://opentelemetry.io/).

### Implementation and runtime

| Project | Areas of interest |
| --- | --- |
| [Strykelang](https://github.com/MenkeTechnologies/strykelang) | Language implementation, bytecode compilation, and runtime architecture. |
| [Zshrs](https://github.com/MenkeTechnologies/zshrs) | Language implementation in Rust, execution contexts, and compatibility testing. |
| [FuseVM](https://github.com/MenkeTechnologies/fusevm) | Shared execution infrastructure, virtual machines, instruction fusion, and JIT compilation. |
| [Monty](https://github.com/pydantic/monty) | Embeddable interpreter architecture, sandboxed execution, host-controlled capabilities, resource limits, and external function integration. |

### Analysis and developer tooling

| Project | Areas of interest |
| --- | --- |
| [TypeScript Go](https://github.com/microsoft/typescript-go) | Semantic analysis, type checking, symbol resolution, and language services. |
| [Mago](https://github.com/carthage-software/mago) | Integrated parsing, analysis, linting, and formatting. |
| [EmmyLua](https://github.com/EmmyLuaLS/emmylua-analyzer-rust) | Static analysis of dynamic languages, semantic indexing, and workspace analysis. |
| [Biome](https://github.com/biomejs/biome) | Lossless syntax trees, diagnostics, formatting, and unified tooling. |
| [Oxc](https://github.com/oxc-project/oxc) | High-performance parsing, arena allocation, AST traversal, and semantic infrastructure. |
| [Oxlint](https://oxc.rs/) | Semantic linting, diagnostics, and automated fixes. |
| [Oxfmt](https://oxc.rs/) | AST-aware formatting and formatting performance. |
| [Tree-sitter](https://github.com/tree-sitter/tree-sitter) | Incremental parsing, error recovery, syntax queries, and editor integration. |

Inspiration does not constitute adoption. Each language feature and implementation strategy is evaluated independently against Nieve's design goals.

See [Inspirations and technical references](docs/inspiration.md) for a comprehensive breakdown, including language specifications, standard library documentation, RFCs, implementation repositories, and version references.

## Non-goals

Nieve does not aim to:

- reproduce an existing language with different syntax;
- support every programming paradigm or language feature;
- provide unlimited configuration of fundamental conventions;
- require a centralized package registry;
- treat embedding as a secondary use case;
- sacrifice static analyzability solely for syntactic convenience;
- introduce specialized configuration languages where structured language
constructs are sufficient.

## Design status

| Area | Status |
| --- | --- |
| Language identity | Proposed |
| Naming conventions | Established direction |
| Filesystem conventions | Established direction |
| Module organization | Established direction |
| Package organization | Established direction |
| Workspaces | Established direction |
| Dependency management | Exploring |
| Syntax and grammar | Exploring |
| Type system | Exploring |
| Attributes | Exploring |
| Reflection | Exploring |
| Embedding architecture | Exploring |
| Memory management | Undecided |
| Execution model | Monty-style boundary preferred; integration unverified |
| Named requirements and typed contexts | Preferred direction |
| Computational effects and resources | Preferred direction; exact grammar open |
| Structured concurrency, layers and tracing | Exploring |
| Standard library | Undecided |
| Static analyzer | Planned |
| Formatter | Planned |
| Linter | Planned |
| Language server | Planned |

## License

[MIT](./LICENSE)
