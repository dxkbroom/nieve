# Extensible tooling and embedded language services

Status: exploratory design, not a finalized specification. The goal is to let ecosystem packages
extend semantic analysis and editing for their own literals, attributes and resources without
extending Nieve's grammar, modifying the core compiler or shipping a separate LSP server for each
DSL. The names, signatures, manifest attributes and directory layout in this document are candidates
for future design.

## 1. Design goals

- The compiler, analyzer, `nieve check`, formatter and LSP share a semantic model and stable
  declaration identities.
- A `literal` declaration owns its interpretation signature and compile-time validation; tooling
  attaches to a specific parameter, not merely a string matching a name.
- External packages can contribute grammar assets and services. Nieve ships a minimal set such as
  numeric literals, Markdown, Version and possibly VersionRequirement; they should exercise the same
  public interfaces as ecosystem packages.
- Build validation is deterministic under declared inputs and permissions. Editor-only services must
  not change program meaning, and should operate even on incomplete or invalid input.
- No dedicated `plugin` keyword or second manifest is required in the preferred direction. A package
  exports ordinary and specialized callables, descriptors and resources; the consuming workspace
  controls activation.

## 2. Responsibilities

| Facility | Responsibility |
| --- | --- |
| `literal` | Compile-time interpretation and construction |
| `attribute` | Semantic effects, configuration and service association |
| `LanguageService` | Candidate descriptor of editor capabilities |
| `TreeSitterGrammar` | Candidate descriptor of grammar and query assets |
| `nv::tooling` | Common tooling request/response contracts |
| Nieve analyzer | Resolve literal identities, parameters, source regions and configuration |
| Nieve LSP | Route requests and translate common results into editor protocol responses |
| Editor integration | Load supported grammars, render highlights and apply edits |

Do not conflate Tree-sitter with LSP: parsing and lexical highlighting can be supplied by a grammar
and queries, while schema-aware diagnostics, completion, hover and navigation need additional
semantic information. Ordinary syntax-only injection queries cannot resolve arbitrary imports,
aliases, overloads or parameter bindings. Semantic injection is a proposed editor integration, not
an existing standard LSP facility.

## 3. Example provider workspace: PostgreSQL and SQLite

A repository can distribute several packages and their shared contracts without requiring a central
registry.

```text
nieve-sql/
├── workspace.nv
├── nieve.lock
└── packages/
    ├── sql/
    │   ├── package.nv
    │   └── src/
    │       ├── query.nv
    │       ├── schema.nv
    │       └── diagnostics.nv
    ├── postgres/
    │   ├── package.nv
    │   ├── src/
    │   │   ├── literals.nv
    │   │   ├── attributes.nv
    │   │   └── tooling/
    │   │       ├── service.nv
    │   │       ├── completion.nv
    │   │       └── formatting.nv
    │   ├── resources/tree-sitter/
    │   │   ├── grammar.wasm
    │   │   └── highlights.scm
    │   └── test/
    └── sqlite/
        ├── package.nv
        ├── src/
        │   ├── literals.nv
        │   ├── attributes.nv
        │   └── tooling/
        │       └── service.nv
        ├── resources/tree-sitter/
        │   ├── grammar.wasm
        │   └── highlights.scm
        └── test/
```

`resources/` is a candidate conventional directory for packaged non-source assets. The workspace
membership/discovery and resource resolution APIs remain open. This structure does not require the
grammar itself to be written in Nieve, nor assume that a suitable WASM grammar for every SQL dialect
is already available.

### 3.1 Common semantic contracts

The following are interface sketches; bodies and routine imports are intentionally omitted. Trait
and generic syntax is provisional.

```text
// sql/src/query.nv
pub trait Dialect;

pub struct Sql<D, T>
when D: Dialect {
    // Representation omitted.
}

// sql/src/diagnostics.nv
pub error SqlDiagnostic;
```

`D` identifies the dialect and `T` the intended result type. Actually validating a query's result
shape requires schema/type information and an appropriate implementation; the generic parameter by
itself does not guarantee that shape.

### 3.2 PostgreSQL literal

```text
// postgres/src/literals.nv
pub struct PostgreSql;
impl Dialect for PostgreSql;

#[tooling::embedded(
    parameter: source,
    service: tooling::postgres_service,
)]
pub literal <T> postgres_sql(
    _ source: TextLiteral,
    strict: Bool = true,
) -> Sql<PostgreSql, T>
throws SqlDiagnostic;
```

### 3.3 SQLite literal

```text
// sqlite/src/literals.nv
pub struct SQLite;
impl Dialect for SQLite;

#[tooling::embedded(
    parameter: source,
    service: tooling::sqlite_service,
)]
pub literal <T> sqlite_sql(
    _ source: TextLiteral,
    version: Version = #:Version("3.45.0"),
) -> Sql<SQLite, T>
throws SqlDiagnostic;
```

The SQLite version is an illustrative configured dialect version, not a statement of the latest
SQLite release. These literal families have independent signatures, diagnostics and services. The
`parameter: source` argument is a semantic parameter reference, not the string `"source"`; its
binding and forward-reference rules require specification.

A type-associated form could also be provided where permitted by the future coherence rules. Named
interpreters avoid having to modify the common `Sql` type.

The bundled `nv::lang::tooling` module declares the attribute with its target and parameter
types, so the checker validates and stores each use. Nothing consumes the stored value yet.

```nieve
#[meta::targets([.Function])]
pub attribute embedded(parameter: ParamRef, service: CallableRef);
```

## 4. Implementor-facing service contracts

One candidate API is a typed descriptor with optional callbacks. Packages define ordinary functions,
subject to a tooling-phase execution contract. These are Nieve abstractions rather than necessarily
exact LSP wire types.

```text
pub function complete(_ request: CompletionRequest)
    -> List<CompletionItem>;

pub function hover(_ request: HoverRequest)
    -> Option<Hover>;

pub function definition(_ request: DefinitionRequest)
    -> List<Location>;

pub function diagnose(_ request: DiagnosticRequest)
    -> List<Diagnostic>;

pub function format(_ request: FormattingRequest)
    -> List<TextEdit>;

pub function code_actions(_ request: CodeActionRequest)
    -> List<CodeAction>;
```

A service may also consume explicitly supplied contextual requirements such as an immutable database
schema. The descriptor contract must specify allowed effects and how the host satisfies
requirements, rather than erase arbitrary callback effects.

```text
// Alternative schema-aware callback sketch.
pub function complete(_ request: CompletionRequest)
    -> List<CompletionItem>
requires database_schema;
```

Descriptors reference eligible functions by semantic identity, not native pointers. The relationship
between constant descriptor construction and callable references needs to be formalized.

```text
// postgres/src/tooling/service.nv
pub const postgres_service = LanguageService(
    id: "postgresql",
    grammar: TreeSitterGrammar(
        wasm: path("resources/tree-sitter/grammar.wasm"),
        highlights: path("resources/tree-sitter/highlights.scm"),
    ),
    completion: complete,
    formatting: format,
    hover: hover,
    definition: definition,
    diagnostics: diagnose,
    code_actions: code_actions,
);
```

```text
// sqlite/src/tooling/service.nv
pub const sqlite_service = LanguageService(
    id: "sqlite",
    grammar: TreeSitterGrammar(
        wasm: path("resources/tree-sitter/grammar.wasm"),
        highlights: path("resources/tree-sitter/highlights.scm"),
    ),
    completion: complete,
    formatting: format,
);
```

Not all capabilities are required. `path` uses the package resource resolution model; the exact path
anchoring convention remains open. Whether `LanguageService` should be a fixed descriptor, a
collection of typed extensible tooling operations or a hybrid is a major unresolved question.

## 5. Package discovery and workspace activation

```text
// packages/postgres/package.nv
#![project::package(data::postgres, version: #:Version("1.0.0"))]
#![project::dependency(data::sql, source: workspace())]
#![project::tooling(
    services: [data::postgres::tooling::postgres_service],
)]
```

```text
// packages/sqlite/package.nv
#![project::package(data::sqlite, version: #:Version("1.0.0"))]
#![project::dependency(data::sql, source: workspace())]
#![project::tooling(
    services: [data::sqlite::tooling::sqlite_service],
)]
```

A consumer uses ordinary decentralized dependencies. The repository URL is a placeholder, not an
existing package.

```text
// consumer package.nv
#![project::package(app, version: #:Version("1.0.0"))]
#![project::dependency(data::postgres, source: git(
    "https://example.org/nieve-sql.git", tag: "v1.0.0",
))]
#![project::dependency(data::sqlite, source: git(
    "https://example.org/nieve-sql.git", tag: "v1.0.0",
))]
```

```text
// consumer workspace.nv
#![tooling::enable(data::postgres, data::sqlite)]
```

`project::tooling` advertises services; `tooling::enable` expresses candidate workspace activation.
Neither grants arbitrary filesystem, network or native execution access. Registration must fit the
bootstrap ordering of package resolution; in particular the core version interpreter and manifest
attributes need to be available before loading dependencies, while exported services can be resolved
in a later phase. Exact rules for manifests, permissions and tooling dependency resolution remain
open.

## 6. Consumer use

```text
// consumer src/queries.nv
#![scope::import(data::postgres::literals, literals: [postgres_sql])]
#![scope::import(data::sqlite::literals, literals: [sqlite_sql])]
```

```text
struct User {
    id: Int,
    name: String,
}

const remote_query = #:postgres_sql<User>("""
    SELECT id, name
    FROM users
    WHERE active = true
    """);

const local_query = #:sqlite_sql<User>("""
    SELECT id, name
    FROM cached_users
    """);

// Inferred:
// remote_query: Sql<PostgreSql, User>
// local_query: Sql<SQLite, User>
```

The `literals:` import selector is a proposal consistent with existing categorized imports. No
standalone import statement is introduced. The analyzer routes each embedded region using its
resolved literal and parameter identities, including imports/aliases once their rules are specified.
For example, PostgreSQL's `DISTINCT ON` form may be accepted by PostgreSQL validation and rejected
by a SQLite validator. Grammar and dialect validation are not necessarily the same operation.

## 7. Schema-aware configuration

A package could export a schema attribute producing a typed materialized effect. The consumer
supplies a local resource rather than implicitly opening a database connection.

```text
// Each dialect package may export its own schema attribute.
pub attribute schema(_ source: Resource) -> SchemaEffect;
```

```text
// Candidate consumer package configuration.
#![data::postgres::schema(path("schema/postgres.sql"))]
#![data::sqlite::schema(path("schema/sqlite.sql"))]
```

The same schema snapshot and provenance should be visible to build validation and tooling, subject
to phase-specific permissions. Scope, schema merge/override rules, invalidation, and how an effect
becomes a contextual requirement binding are unresolved. Network access or live database
introspection would require separate authorization and a reproducibility policy. SQL syntax
validation does not guarantee schema compatibility, runtime safety or safe query parameterization.

## 8. Editor integration and source maps

Proposed request flow:

```text
Nieve source + workspace configuration
    -> syntax tree and semantic resolution
    -> embedded argument region + language service identity
    -> decoded embedded document + source map + semantic inputs
    -> grammar / tooling callback
    -> diagnostics, edits, tokens, completions or locations
    -> map results back to original Nieve document
    -> LSP / editor adapter
```

The Nieve Tree-sitter grammar recognizes `#:` invocations, generic target syntax and arguments
without understanding SQL or Markdown. Conventional injection queries can provide syntax-only
highlighting as a fallback where supported. Semantically resolved regions may require
editor-specific integration, virtual documents or LSP semantic tokens; no assumption that every
editor can load arbitrary grammars dynamically. A package may provide Tree-sitter grammar assets
(WASM is a candidate distribution format) and highlight queries; ABI compatibility, validation, load
restrictions and editor support need investigation. A literal may attach different languages to
different parameters, such as HTML and CSS.

Source mapping must preserve escapes, multiline indentation, original spans and offset encodings.
Edits need safe reverse mapping and quoting; a formatting action must not accidentally change
literal meaning. Completion and diagnostics should support incomplete input with error-tolerant
parsing. Do not require execution of a successful literal interpreter before editor service
discovery. Cancellation, budgets, versioned document snapshots, caching and stale results must be
addressed. The editor service may enrich diagnostics, but mandatory build errors come from the
compiler's validation contract.

## 9. Trust and phase boundaries

Separate advertised services, workspace activation and permissions. Compiler extensions (literal
interpretation, loaders, attributes and macros) participate in analysis/build semantics. Optional
tooling extensions (completion, hover, formatting, navigation) are editor-phase computations. They
should run under distinct capability sets and resource limits, with explicit dependencies and no
ambient native authority. Grammar assets also require validation and resource limits. Untrusted
dependencies must not be able to silently run arbitrary host code merely by being installed. A
disabled optional editor extension must not change the meaning of a valid program; a required
interpreter that cannot be executed must yield a clear build diagnostic, not silently skip
validation.

No decision is made here about plugin process isolation, VM execution, native ABI, WASM loaders or
scheduling. Those belong to later implementation design.

## 10. Open questions

- Fixed callback descriptor versus independently registerable operations, service composition and
  version negotiation.
- Source-aware request types, semantic database projections, access to expected type and enclosing
  declarations, cancellation and bounded diagnostics.
- Package bootstrap, manifest attribute activation, trust UI, permissions, lockfile and
  reproducibility of packaged assets.
- Grammar and query distribution, editor-specific injection support, highlighting fallback, nested
  embeddings and virtual documents.
- Configuration effects and contextual requirements; per-package/module schemas, overlays and cache
  invalidation.
- Tooling effect constraints, callback eligibility, incremental analysis and protection from cyclic
  service evaluation.
- Testing APIs for literal diagnostics, completions, formatter round trips and schema validation.
- Minimal standard-library implementations of Markdown, Version and numeric literal services using
  the public extension mechanism.

## References for later investigation

These are upstream reference entry points, not claims of verified current compatibility with Nieve.

- [Tree-sitter language injection queries](https://tree-sitter.github.io/tree-sitter/3-syntax-highlighting.html#language-injection)
- [Neovim Tree-sitter documentation](https://neovim.io/doc/user/treesitter.html)
- [Helix language configuration](https://docs.helix-editor.com/languages.html)
- [VS Code embedded language services](https://code.visualstudio.com/api/language-extensions/embedded-languages)
- [Language Server Protocol](https://microsoft.github.io/language-server-protocol/)

See [typed literals](typed_literals.md), [attributes](attributes.md),
[packages and modules](modules.md), [compile-time evaluation](comptime.md) and
[architecture](architecture.md).
