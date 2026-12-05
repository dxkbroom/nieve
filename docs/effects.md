# Computational effects and effect polymorphism

The frontend checks typed errors, suspension, and associated effects. Contextual requirements
and effect transformations remain design topics. Computational effects are distinct from
materialized attribute effects in [attributes](attributes.md).

## Effect declarations

`throws A | B` limits the errors that may propagate from a callable. Suspension remains
inferred when a declaration has only `throws`. Use `effects suspend` to permit suspension
with no thrown error, or `effects suspend throws A | B` to set both ceilings. A declaration
with no effect clause infers effects from its calls. The frontend rejects suspension in a
parameter default and in a context with a nonsuspending ceiling.

```nieve
function sum<I>(_ items: I) -> Int effects I::Next when I: Iterator<Int> {
    var total = 0;
    for value in items {
        total = add(total, value);
    }
    total
}

function sum_now<I>(_ items: I) -> Int when I: Iterator<Int>, I::Next: NonSuspending {
    sum(items)
}
```

`effects I::Next` uses the associated effect of the iterator's implementation. An implementation
chooses the effect with `effect Next = suspend throws E;` or chooses an empty set with
`effect Next = ;`. A trait method declares the ceiling that all implementations must respect.
`NonSuspending` and `Infallible` restrict an associated effect in a `when` clause.
See [traits and effects](reference/syntax/traits.md).

Calls use ordinary syntax even when a callee can suspend. Effects of argument evaluation and
invocation are tracked separately. In partial application, bound arguments evaluate at
construction and callee effects belong to the derived callable. Virtual-machine cancellation and
runtime defects are outside the typed error set.

## Proposed general effect parameters

The current generic projection is a trait's associated effect. A future `effect E` binder could
describe effects of arbitrary callbacks. Contextual requirements need their own kind and evidence.
Representation, syntax, and constraints for those binders remain open.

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

These signatures sketch future effect-polymorphic notation. The frontend recognizes `try` and
`try_report` by their bundled identities. A handler captures typed errors in its result and
propagates suspension.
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
