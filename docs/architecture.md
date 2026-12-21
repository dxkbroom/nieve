# Language architecture

Nieve is a semantic-first, embeddable general-purpose language. Its compiler, analyzer and tooling
share an understanding of the language rather than reconstructing semantics independently.

## Design baseline

- Rust implements the frontend, compiler, analyzer, linter, formatter, LSP, CLI and embedding
  infrastructure.
- FuseVM is the underlying execution foundation; Nieve should reuse its instruction and execution
  infrastructure rather than implement an independent VM.
- Strict conventions govern project organization. Extensibility adds capabilities, not alternative
  package layouts or grammars.
- Names use `snake_case` for ordinary identifiers, `PascalCase` for type-level identifiers, and
  `SCREAMING_SNAKE_CASE` for constants.
- The source extension is `.nv`; the language identifier is `nieve`.
- Semantic metadata is structured, typed, discoverable and reusable by tooling and hosts.

## Shared semantic model

```text
Source / external resources / host descriptors
                 |
       Rust frontend and resolver
                 |
          Semantic database
        /        |         \
   Analyzer    Compiler    Documentation / LSP / lint
                 |
             Nieve IR
                 |
         FuseVM instructions
                 |
          Runtime / host
```

The semantic model includes entities, scopes, types, declaration identities, CodeObjects, attribute
instances, materialized effects and dependency provenance. Runtime reflection uses retained
projections of this model, not necessarily the full compiler database.

Compile-time and runtime execution have distinct capability environments. Compile-time execution
uses tracked compiler inputs for reflection and declared resources. Runtime execution uses the
host bindings and grants supplied by the entry point.

## Implementation today

The semantic database supplies checked bodies and resolved call targets. Runtime functions,
constants, attributes, and literal hooks share checked HIR in `nieve_ir`. Structural lowering
handles their blocks, bindings, control flow, patterns, and ordinary expressions. The compiler
links its unresolved declaration references and compiler-service calls before instruction lowering.
Both phases then lower through Nieve IR and execute the resulting chunks in `nieve_vm` on FuseVM.

The intrinsic registry in `nieve_ir` records each declared hook and its implementation status.
Pure value operations and formatting are implemented in `nieve_vm`, along with the lowering
and execution of arithmetic and control flow. The execution environment supplies tracked
compiler queries or runtime host calls. The two phases use the same VM value interface and
instruction source-location metadata, with separate execution budgets.

The crates layer as follows:

```text
nieve_base                 FileId, VfsPath, Diagnostic, positions
nieve_syntax               tree-sitter parse, owned AST, syntax-only editor features
nieve_ir                   shared HIR, IR, intrinsic identities, execution values
nieve_vm                   chunk lowering, value intrinsics, FuseVM execution
nieve_analysis             resolution, types, effects; salsa inputs and queries (db)
nieve_session              Session (the one writer) and Snapshot (read-only, Send)
nieve (CLI)  nieve_lsp  nieve_embed
```

A `Session` owns the Salsa database. It stores source text, incremental parse trees, owned
top-level items, packages and workspaces. The bundled `nv` inputs and host packages use high
durability. The main query paths are:

```text
package graph -> package inputs -> module identities
file parse -> item_ast -> item headers -> item_tree -> package_scope
                   |                                       |
                   |                    function_signature, struct_data, enum_data
                   |                                       v
                   +-> function_body (item-relative) -> infer_body <- typed lookup queries
                                            |
                        +-------------------+-------------------+
                        v                   v                   v
                 function_effects   body_file_diagnostics   body_projected_model
                        |                   |                   |
                        +-------------------+--------+----------+
                                             v        v
                                  file_diagnostics   file_model
                                             \        /
                                              v      v
                                         absolute editor coordinates
```

An owned item stores byte offsets relative to its start. The declaration pass still works in
segmented file coordinates assembled from `item_tree` headers. Cached `infer_body` results stay in
item-relative coordinates. Per-function queries project those results into the declaration pass:
`body_file_diagnostics` merges diagnostics and effects for `file_diagnostics`;
`body_projected_model` feeds `file_model` without re-cloning every body on each check. Consumers
still see absolute coordinates after the file-level merge. A body edit can reuse the other items and
the file's declarations. The file AST used by the CLI is assembled from the owned items.

The package scope resolves declarations and imports. Module, name, signature, struct, and
per-type method queries expose comparable projections keyed by stable declaration identities.
`methods_named` is keyed by the type and the member name, so a body that never uses a type does not
re-run when that type gains an impl. Body inference depends only on the typed entries a body uses,
so unrelated declaration moves reuse cached bodies while edits that change an overload family or a
name a body reads still re-run the affected bodies.

Callable effects follow the call graph and use a Salsa cycle fixpoint for recursion. Diagnostics
and editor models read bodies from their own file. Hover and definition can read the target file as
well. Reference queries use an index keyed by declaration identity.

An edit within an intact function can validate error recovery against a scratch parse of just that
function. The parser uses a fresh file parse when the edit can affect recovery across items.

Every consumer reads through a `Snapshot`. `nieve check` builds a session for one run. The language
server keeps one session for its lifetime, applies `didChange` edits incrementally and answers each
request on a snapshot in its own thread. A request that a newer edit cancels answers
`ContentModified`. `nieve_embed` gives each VM an `Engine` with one session, in which scripts are
checked against host packages: `.nv` declarations whose bodyless functions the host implements.

## Computational contracts and runtime boundary

The semantic database records callable effect sets (typed expected errors, named requirements,
suspension), optional dependencies, effect-polymorphic substitutions and pending managed-lifetime
effects. These are distinct from materialized attribute effects. Context<R> stores typed
materialized bindings; provide overlays a context. Layer recipes and memoization remain separate
construction concerns. Userland functions can express verified effect transforms.

A managed lifetime tree underlies resource_scope and coroutine_scope; no public bare scope
requirement yet. Contextual defer, using, launch, async and scope helpers are library APIs over
trusted runtime primitives. Report, Cause and Exit form shared diagnostic and outcome
infrastructure. throw/try/try_report/provide are compiler-recognized callables rather than new
statement grammar. The runtime must preserve scope ownership and finalization effects; precise
algebra and lifetime escape checks remain open.

Rust retains native resources and grant policies. Host calls suspend the relevant guest computation
and emit typed requests; Rust dispatches operations and submits encoded responses. Initial
direction: cooperative guest execution with concurrent host IO, host-controlled dispatchers and
multiple outstanding requests. This is a desired integration contract, not a verified FuseVM feature
set. The same semantic registration supplies analyzer information without running native operations.
Compile-time and runtime authority remain separate.

## Explicit literals and extensible language services

Qualified hash prefixes identify compile-time facilities. `#:` selects a literal callable by
semantic identity and explicit generic arguments, without contextual reinterpretation or implicit
numeric conversions. `widen<T>` is an intrinsic for checked type abstraction, not numeric
conversion. Literal interpreters can preserve source spans and exact numeric/text input. Their
validated results can feed attributes, ordinary expressions and loaders.

The exploratory tooling model attaches language-service descriptors to literal parameters, resolves
embedded regions through the semantic database, and delegates editor operations to workspace-enabled
package services. Tree-sitter grammars and queries may support syntax-only injections; semantic
regions and dynamic grammar support depend on editor integration. Compiler validation remains
independent of optional tooling activation. Package extension authority is bounded by phase-specific
permissions and resource budgets. See [tooling extensions](tooling.md); implementation strategy is
deferred.

## Design documents

- [Packages, modules and scopes](modules.md)
- [CodeObjects, symbols and resources](code_objects.md)
- [Attributes and effects](attributes.md)
- [Callable declarations and overloads](callables.md)
- [Lambdas](lambdas.md)
- [Value flow](value_flow.md)
- [Compile-time evaluation and macros](comptime.md)
- [Numeric types](numeric_types.md)
- [Typed literals](typed_literals.md)
- [Generics](generics.md)
- [Collection initializers](reference/syntax/collection.md)
- [Extensible tooling (exploratory)](tooling.md)
- [Embedding and semantic tooling](embedding.md)
- [Callable signatures](signatures.md)
- [Operations](operations.md)
- [Semantic contracts](contracts.md)
- [Bindings](bindings.md)
- [Errors and reports](errors.md)
- [Requirements](requirements.md)
- [Context and provisional layer design](context.md)
- [Computational effects](effects.md)
- [Managed resources and provisional concurrency](resources.md)
- [Capabilities](capabilities.md)

These documents record agreed design directions and explicitly identify proposed syntax or
unresolved semantics. Examples are illustrative, not a complete executable language specification.
