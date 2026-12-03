# Typed contexts and provisioning

Status: preferred separation of materialized Context from construction recipes; type-level syntax is
illustrative. See [requirements](requirements.md) and [effects](effects.md).

## Context as a first-class value

`Context<R>` is a typed heterogeneous collection of already materialized bindings keyed by
requirement identity. R is a requirement set, not a union of service types. A context is an ordinary
value with ordinary lexical visibility; a `let` is not a global registry. Context bindings are
persistent/immutable: adding or replacing a binding returns a new context. The values themselves may
be mutable according to the future memory model.

```text
function production_context() {
    Context()
        .add(config, ProductionConfig())
        .add(logger, ProductionLogger())
}

// Inferred:
// function production_context() -> Context<config, logger>;
```

Assume the constructors are pure, infallible and nonsuspending. Export/import reusable constructors
through ordinary modules. Use normal arguments when explicitly passing contexts.
`Context<primary_database, replica_database>` keeps same-type bindings distinct. Context operations
use statically resolved declaration references, not string keys.

```text
let production = production_context();
let settings = production.get(config); // Config
let span = production.get_optional(trace_span); // Option<Span>
let testing = production.add(config, TestConfig());
```

Mandatory get requires static membership; attempting `production.get(repository)` when repository is
absent is a diagnostic. Optional get returns None if absent. `merge` and projection are useful
candidates; explicit right-biased replacement is preferred for intentional overrides, duplicate
entries in a literal/graph should be diagnosed unless explicitly replaced. Exact API names and
generic set grammar remain open.

## Installing the context

`provide` is a compiler-recognized callable, not special statement syntax. Preferred: it accepts a
materialized Context and an explicit callable (trailing lambda). It overlays the current environment
for the body; it does not replace unrelated bindings. Previous `with(...)` and variadic
providers/bind examples are superseded by this direction.

```text
function run_silently() {
    provide(Context().add(logger, SilentLogger())) {
        process_orders();
    };
}

// Inferred (assuming process_orders requires config, logger only):
// function run_silently() -> Unit
// requires config;
```

The overlay lasts through the invocation, including suspension, with correct restoration on normal
return, error and cancellation. Nested calls automatically see the active context. Context creation
alone does not install anything. A Context does not own task/resource lifetimes or grant authority;
provide alone is not a managed-scope constructor.

```text
function provide<T, requirements R, effect E>(
    _ context: Context<R>,
    _ action: function() -> T effects E,
) -> T
effects satisfy(E, R);
```

This is a candidate signature: satisfy subtracts supplied contextual requirements from E, leaving
errors, suspension and pending lifecycle obligations intact. Deferred obligations must retain the
environment they need or expose residual requirements; they cannot be erased by a temporary overlay
that expires before execution. Context construction effects occur before provide and remain visible.
User-written helpers may express and verify the same transformation.

## Current context projection

Prefer explicit typed projection rather than an unrestricted ambient service locator or a recursive
context requirement.

```text
function extract_context() {
    Context::current<config, logger>()
}

// Inferred:
// function extract_context() -> Context<config, logger>
// requires config, logger;
```

Equivalent to constructing a context with explicit lookups. A projection cannot turn scoped values
into unbounded values; exact lifetime rules remain open. Optional projection and generically
forwarding subsets are future work. Deep calls needing a service use `logger()` rather than
receiving Context manually. A hidden runtime argument is an implementation option.

## Layers and memoization (provisional)

Separate four identities: requirement (binding key), layer (construction recipe), instance
(constructed value), memoization boundary (sharing lifetime). Context stores instances; Layer
describes construction; a cache/MemoMap remembers materializations; a resource scope owns
finalization. A constructor can be an ordinary function with inferred dependencies and a static
association to a requirement:

```text
let repository_layer = Layer(repository, build: create_repository);
```

Candidate convenience method: `base.build(repository_layer)` produces an augmented materialized
context, potentially requiring a resource scope. `fresh: true` requests separate construction. These
APIs are not yet settled. Layer recipes are not arguments to provide under the current direction.
Shared dependency graph nodes should build once per compatible memoization boundary, with concurrent
single-flight construction, cycle/missing/duplicate detection, failure cleanup and reverse
dependency release. Independent nodes may build concurrently. No implicit process-global singleton.

Overriding `config` does not retroactively reconstruct an existing database instance. Explicit fresh
construction may use the new config. If the same layer is requested again with different
construction dependencies, prefer a diagnostic over silent reuse or rebuilding; precise cache key
and policy are open. Stored construction dependencies and invocation-time requirements are distinct.
A generative scope constructor always creates a new lifetime, never memoizes it as a service.

## Embedding and analysis

A context can hold guest-compatible values and runtime-issued interfaces, not native pointers. Host
grants and scope liveness are enforced independently of Context membership. Static effect
satisfaction is not proof of host authorization. Runtime lookup may use linked slots or persistent
overlays; the semantic descriptor records which binding is resolved. Context merging, construction
and retrieval must preserve declaration identity. Open: set kind representation, projection syntax,
optional lookup, override variance, escaping values and scoped capture, complete layer
materialization protocol.
