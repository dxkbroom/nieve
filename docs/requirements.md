# Named contextual requirements

Status: preferred design direction, not a finalized grammar or implementation. See
[context](context.md), [effects](effects.md), [capabilities](capabilities.md) and
[resources](resources.md).

## Declaration identity and access

A requirement names a contextual dependency independently of its associated type. Its stable
semantic declaration identity, not its spelling or the type of its value, is the lookup key.
Ordinary dependencies need not represent security capabilities.

```text
pub requirement primary_database: Database;
pub requirement replica_database: Database;
pub requirement logger: Logger;
```

Two database requirements remain distinct even when both have type `Database`. Register host
declarations before analysis with equivalent descriptors. Requirement declarations may carry normal
metadata attributes. Importing a requirement only makes the identity visible; it does not supply its
value or grant authority.

```text
#![scope::import(
    app::requirements,
    requirements: [replica_database, logger],
)]

pub function find_user(_ id: Int) -> Option<User> {
    let db = replica_database();
    logger().info("Looking up user");
    db.find_user(id)
}

// Inferred:
// suspend function find_user(_ id: Int) -> Option<User>
// throws DatabaseError
// requires replica_database, logger;
```

Assume the database operation suspends and throws DatabaseError, and logging is infallible and
nonsuspending. `replica_database()` resolves a contextual binding; it does not build the provider
anew. Ordinary `let` is sufficient; no `req let`. The binding's type determines normal member
resolution. A host-backed interface can lower its calls to external requests without embedding a
native object.

## Static references, not dynamic keys

Bare `replica_database` denotes a semantic reference in positions that accept requirement identities
(e.g. Context construction). It is not a first-class `Requirement<Database>` runtime value.
Initially avoid dynamic key lookup and identity erasure: they would make required sets and
authorization difficult to predict. A runtime branch between two requirement accesses conservatively
requires both unless statically eliminated. Typed semantic-reference generic arguments are being
explored in [effects](effects.md); general macro syntax is not required to establish these
semantics.

## Inference and propagation

Direct lookup and transitive callable contracts contribute requirements. Combine by set union;
deduplicate by declaration identity. An explicit contract must cover the inferred mandatory and
optional dependency behavior. A mandatory use dominates an optional use of the same identity.
`provide(context)` discharges requirements supplied by that context, not the effects of constructing
the context itself. The analyzer checks default expressions, deferred computations and
task/finalizer registration at their proper execution boundaries.

```text
function load_profile(_ id: Int) -> Profile {
    to_profile(find_user(id))
}

// Inferred (assuming pure to_profile):
// suspend function load_profile(_ id: Int) -> Profile
// throws DatabaseError
// requires replica_database, logger;
```

An invocation sees the active context, not the full environment at closure definition. Explicitly
capturing `let db = replica_database();` captures the value or symbolic interface instead. Capturing
never extends a managed resource lifetime or creates authority. Child tasks inherit their spawning
environment subject to the runtime lifetime and authorization rules.

## Optional consumption

A requirement declaration itself is neither optional nor mandatory. A consumer chooses whether
absence is valid. Preferred semantic shape: `optional trace_span` in a requirement effect; exact
clause grammar is provisional.

```text
requirement trace_span: Span;

function info(_ message: String) {
    logger().emit(message, span: optional(trace_span));
}

// Inferred:
// function info(_ message: String) -> Unit
// requires logger, optional trace_span;
```

Assume logger.emit is infallible and nonsuspending. `optional(trace_span)` is candidate intrinsic
semantic-reference access returning `Option<Span>`; `Context::current` / `get_optional` may supply
an alternative (see context.md). It neither demands the binding nor bypasses authority checks.
Missing optional bindings yield None; a provided but invalid/unauthorized capability is not silently
treated as absent. Optional observation is not automatic default construction. `optional(value)` and
`optional<T>()` as Option constructors are separate candidate overloads; no runtime RequirementRef
or macro is needed merely to support them.

### Tracing (provisional)

Tracing is an ordinary contextual facility, not the reason to introduce a public bare Scope. A span
provider can optionally consult its parent span, create a child span and install it for a
computation; logging works with or without the span. The host may supply trusted trace correlation
metadata and maintain actual native spans. Guest-provided correlation data must not be confused with
trusted host identity. Span closure should follow a managed lifetime; instrumentation must not
bypass cleanup or cancellation rules. Sampling, propagation across remote boundaries, failure policy
and tracing APIs remain open.

## Core requirements

Preferred initial runtime-issued contextual interfaces:

```text
// nv::resource
pub requirement resource_scope: ResourceScope;

// nv::concurrent
pub requirement coroutine_scope: CoroutineScope;
```

Exact module names remain provisional. No public bare `scope` requirement until it earns its keep. A
unified internal lifetime tree may implement both interfaces. They do not automatically imply one
another. Free functions such as defer, using, launch and async consume their respective
requirements. Scope helpers provide them locally.

## Analyzer and runtime

Record requirement identity, associated value type, origin, visibility, metadata, mandatory/optional
use, phase and source provenance. Show unsatisfied dependencies, provider mismatches, transitive
origin, contextual overrides and optional uses in tooling. A hidden runtime environment or slots may
implement lookup; no requirement for a full Context allocation per call. Compile-time and runtime
contexts/authority are separate. See [embedding](embedding.md).

Open: semantic-reference generic syntax, optional lookup spelling, public effect annotation rules,
lifetime and capture checking, capability interface declaration grammar and exact core namespaces.
