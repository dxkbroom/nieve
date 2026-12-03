# Computational effects and effect polymorphism

Status: preferred semantic direction and candidate signature notation, not finalized type-system
grammar. Distinguish computational effects here from materialized attribute/scope effects in
[attributes](attributes.md).

## Effect vocabulary

A computational effect is behavior in a callable contract beyond its successful return value.
Initial dimensions: typed expected errors (`throws`), mandatory/optional contextual requirements
(`requires`), and potential suspension (`suspend`). `throws A | B` is writable, including on a
function type and on a function declaration, and a `type` alias may name that union. On a
declaration, that clause is a ceiling: the body may throw a subset, and an error outside it is
`nv::semantic::escaping_error`. These are not a purity system: mutation, allocation, determinism and
memory/thread safety are not yet modeled by an empty effect set.
Semantic contracts such as calls-in-place and type traits describe guarantees, not effects. Runtime
defects and cancellation remain separate from expected errors. No mandatory await at each suspending
call; analyzer inference and public callable descriptors retain suspension.

```text
function load_user(_ id: Int) -> User {
    database().find_user(id)
}

// Inferred:
// suspend function load_user(_ id: Int) -> User
// throws DatabaseError
// requires database;
```

Effects are upper bounds on behavior, combined conservatively across possible paths. Mandatory
requirements dominate optional uses of the same identity. Effects of argument evaluation are
distinct from invoking the callee. Bound arguments of `$` partial application run at construction;
the original callable's `throws` stay on the derived function type. `>>` unions the `throws` sets of
its stages as ordinary error unions. See [callables](callables.md). Deferred/lazy expressions carry
latent effects; merely constructing a callable is not invoking it. The analyzer must distinguish
when effects occur.
Default parameters, recursion, overload selection, and public effect compatibility require
specification.

## Generic kinds and constraints

Preferred candidate notation:

```text
function benchmark<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects E
requires clock, logger {
    let start = clock().now();
    let value = action();
    logger().info("Completed", duration: elapsed_since(start));
    value
}
```

Assuming clock/logging are infallible and nonsuspending:

```text
function load_report() {
    benchmark { repository().generate_report() }
}

// Inferred:
// suspend function load_report() -> Report
// throws RepositoryError
// requires repository, clock, logger;
```

`T` ranges over types, `effect E` over effect sets, `requirements R` over requirement-identity sets.
These are compile-time semantic kinds, not necessarily runtime types. `when` constrains them (e.g.
`when T: Send, E: NonSuspending`), rather than introducing implicit generic variables.
Send/Sync-like traits are research candidates pending memory design;
NonSuspending/Infallible/ContextFree are candidate compiler-verifiable constraints, not established
interfaces. Explicit generic binders preferred over implicit declarations; kind grammar remains
open.

## Small verified transformations

`satisfy(E,R)` discharges contextual dependencies provided by R. `errors_of(E)` projects expected
error types; `without_errors(E)` removes handled immediate expected errors, not defects,
cancellation, requirements or suspension. `merge_effects(A,B)` is an illustrative set composition.
These names are compile-time semantic operations, not reserved keywords or arbitrary runtime
functions. A transformation in a signature must be verified against the implementation; it does not
create authority or magically handle an effect. Ordinary userland wrappers should express the same
contracts:

```text
function with_testing<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects satisfy(E, config, logger) {
    provide(testing_context(), action)
}
```

Assume testing_context has no extra effects. Full algebraic effect handlers and arbitrary new effect
kinds are deferred research, not necessary for useful higher-order functions. Inspirations: Effect,
Scala context functions and Koka.

## Intrinsic error handlers

```text
function throw<E>(_ error: E) -> Never throws E;
function throw<E>(_ report: Report<E>) -> Never throws E;
function try<T, effect E>(
    _ action: deferred T effects E,
) -> Result<T, errors_of(E)>
effects without_errors(E);
function try_report<T, effect E>(
    _ action: deferred T effects E,
) -> Result<T, Report<errors_of(E)>>
effects without_errors(E);
```

These are semantic contracts, not ordinary implementations. Until `effect E` exists, `try` takes a
deferred `T throws E` internally and returns `Result<T, E>`, leaving later effects alone.
`try { ... }` is the same function with a trailing lambda. `deferred T` is not user-facing syntax.
Error types must be constrained to valid expected-error types; disambiguation of Report overloads
remains necessary. `throw`, `try`, `try_report`, `provide` use ordinary callable invocation syntax,
recognized by resolved identity. See [errors](errors.md).

## Immediate versus lifetime effects

A scope-registered finalizer is not an immediate invocation. A spawned child may fail after its
spawning function returns. A sound contract must describe pending effects and which lifetime owns
them, plus captured context dependencies. A conceptual `complete_scope(E, resource_scope)` moves
relevant finalization effects into the effects of closing that scope; analogous child-completion
transformation for coroutine_scope. Identity of the actual owning lifetime matters, not just the
spelling of a requirement. This is not yet a complete type algebra: nested providers, captured
values, escapes, simultaneous failure and cancellation require careful treatment.

```text
function open_document(_ path: Path) -> File {
    using(filesystem().open(path)) { it.close(); }
}

// Inferred:
// suspend function open_document(_ path: Path) -> File
// throws OpenError
// requires filesystem, resource_scope;
// Pending finalization at resource_scope: CloseError, may suspend.
```

```text
function read_document(_ path: Path) {
    try_report {
        scoped {
            let file = open_document(path);
            file.read()
        }
    }
}

// Inferred (single expected failure case):
// suspend function read_document(_ path: Path)
//     -> Result<Buffer, Report<OpenError | ReadError | CloseError>>
// requires filesystem;
```

The outer handler observes completion including cleanup; an inner try around acquisition does not
catch future release errors. Compound expected failures still require a lossless representation. Do
not claim that a simple error union encodes multiplicity or ordering. Scope closure must expose
failures according to its policy. Requirements of callbacks need to be available at invocation, or
retained through valid captured environments, not silently dropped by effect subtraction.

## Tooling and open work

Descriptors record immediate/latent effects, generic variables, substitutions, scope ownership,
optionality, source provenance and verified transforms. Show inferred public contracts and
suspension/cleanup boundaries in IDE and CLI. Host descriptors follow the same contracts but host
authorization is independent. Compile-time contexts are distinct. Open: effect-kind syntax,
subeffecting, recursive inference, conditional effects, lifetime-indexed obligations, exact
errors_of and compound capture behavior, general compile-time reflection vs fixed semantic
vocabulary, constraints and representation in IR/ABI.

References: [Effect](https://effect.website/),
[Koka](https://koka-lang.github.io/koka/doc/index.html),
[Scala 3 context functions](https://docs.scala-lang.org/scala3/reference/contextual/context-functions.html),
[Kotlin coroutines](https://kotlinlang.org/docs/coroutines-overview.html).
