# Semantic contracts and flow analysis

Companion to `signatures.md`, `callables.md`, `operations.md`, `errors.md`, `attributes.md` and
`bindings.md`. The frontend implements calls-in-place and return implications through the
`contract::` attributes. Runtime ABI and additional proof rules are design work.

## 1. Motivation and inspiration

Nieve is callable-first: library functions should be able to expose control-flow knowledge without
adding syntax to the parser. A callable signature describes invocation; a contract describes
relationships between inputs, outcomes and callback execution. Documentation is not a proof.
Contracts must be represented as typed semantic data, available to the analyzer, compiler, IDE and
host.

Kotlin is the primary inspiration. It supports return implications, invocation counts and
experimental extended contracts including `holdsIn`. The latter is restricted to a Boolean parameter
or its negation; do not mistake it for arbitrary theorem proving.

```kotlin
import kotlin.contracts.*

@OptIn(ExperimentalContracts::class)
fun isText(value: Any?): Boolean {
    contract { returns(true) implies (value is String) }
    return value is String
}

@OptIn(ExperimentalContracts::class)
inline fun execute(action: () -> Unit) {
    contract { callsInPlace(action, InvocationKind.EXACTLY_ONCE) }
    action()
}

@OptIn(ExperimentalContracts::class, ExperimentalExtendedContracts::class)
fun whenTrue(condition: Boolean, action: () -> Unit) {
    contract {
        callsInPlace(action, InvocationKind.AT_MOST_ONCE)
        condition holdsIn action
    }
    if (condition) action()
}
```

TypeScript provides a particularly readable predicate and assertion syntax:

```typescript
function isText(value: unknown): value is string {
    return typeof value === "string";
}
function assertText(value: unknown): asserts value is string {
    if (!isText(value)) throw new Error("Expected text");
}
```

Take flow-sensitive narrowing and normal-return assertions from TypeScript, but not unchecked user
claims: a declared predicate can lie. Kotlin offers a broader vocabulary for callback behavior.
Scala's by-name parameters inspire library-defined control flow; they do not themselves prove
invocation counts. Swift autoclosures inspire call-site thunk construction. Nieve combines these
with explicit invocation in the callee.

## 2. Representation

Use `#[contract::calls_in_place(...)]` and `#[contract::implies(...)]` on a declaration or
function type. The fully qualified prefix `nv::contract::` is also accepted.

Attribute arguments are symbolic. In `#[contract::calls_in_place(action, count: .ExactlyOnce)]`,
The bundled module `nv::lang::contract` declares both attributes. `calls_in_place` takes a
`ParamRef` and a `CallCount`. For an implication, `when:` takes an `Outcome` and `condition:`
takes a `TypeTest`. The compile-time form `is<String>(value)` builds a `TypeTest` from a type
and a parameter reference. The compiler verifies the guarantee before callers can use it.

## 3. Outcomes and refinements

```nieve
#[contract::implies(when: .Returned(true), condition: is<String>(value))]
function is_text(_ value: Any) -> Bool {
    is<String>(value)
}
```

The supported outcomes are `.Returned(true)`, `.Returned(false)`, and `.ReturnedNormally`.
The verified outcome narrows a stable place. An implication for one Boolean outcome establishes
only that outcome's condition. An ordinary complete `is<T>` test establishes both an
intersection on success and the remaining alternatives on failure. The bundled `not` declares
a negation contract, so either outcome of `not(is<T>(value))` carries the opposite refinement.

## 4. Invocation counts

```nieve
#[contract::calls_in_place(action, count: .AtMostOnce)]
function when_ready(_ ready: Bool, _ action: function() -> Unit) -> Unit {
    if ready { action(); };
}

function choose(_ ready: Bool) -> Int {
    when_ready(ready) { return 1; };
    0
}
```

The count is one of `.ExactlyOnce`, `.AtMostOnce`, `.AtLeastOnce`, or `.Unknown`.
Each form promises that invocation occurs within the call and that the callback cannot escape.
A direct lambda argument to such a parameter can return from the enclosing function, jump to an
enclosing loop, or capture a writable-place parameter across verified calls-in-place boundaries.

`try` and `try_report` declare `.ExactlyOnce`. `Option.map`, `Result.map`, and
`Result.map_err` declare `.AtMostOnce`.

## 5. Additional contracts

Entry implications for callbacks, short-circuit evaluation across variadic arguments, and
assertion or requirement contracts need additional syntax and verification rules. Their proof must
account for evaluation order, mutation between callback invocations, and effects on skipped paths.

## 6. Verification

The checker follows control flow, validates callback counts, and checks that the callback stays in
place. At a branch it conservatively joins the paths' invocation counts. Loops may widen the count
range. It verifies each outcome claimed by an implication before flow analysis uses that fact.

```nieve
#[contract::calls_in_place(action, count: .ExactlyOnce)]
function invalid(_ enabled: Bool, _ action: function() -> Unit) -> Unit {
    if enabled { action(); };
}
```

The missing call on the false path reports `nv::contract::invocation_count`. The checker uses
`nv::contract::escaping_callback` for an escaping callback, `nv::contract::unverified` for an
unproved guarantee, and `nv::contract::invalid_contract` for an invalid attribute argument.

## 7. Function types

```nieve
type Executor =
    #[contract::calls_in_place(action, count: .AtMostOnce)]
    function(_ action: function() -> Unit) -> Unit;

#[contract::calls_in_place(action, count: .ExactlyOnce)]
function execute(_ action: function() -> Unit) -> Unit { action() }

function executor() -> Executor { execute }
```

A callable assigned to a function type with a guarantee must supply it. The reference to
`action` identifies its parameter slot. `.ExactlyOnce` supplies `.AtMostOnce`, so the assignment
above is valid. Through the returned `Executor` value, callers can rely on the type's guarantee.

## 8. Host and tooling

```rust
// Conceptual descriptor; not a FuseVM API.
enum Contract {
    CallsInPlace { parameter: ParameterId, count: InvocationKind },
    HoldsIn { parameter: ParameterId, predicate: PredicateId },
    ReturnsImplies { outcome: OutcomePattern, predicate: PredicateId },
}
```

Host-provided operations and functions share contract descriptors. IDE hints can show narrowing,
deferred evaluation, invocation count, errors and suspension. Incremental analysis invalidates
dependent flow facts when a contract changes. Runtime checks can supplement proof during development
but are not an excuse to trust arbitrary guest metadata.

## 9. Deferred research

Refinement types (positive integers, non-empty lists, index bounds), typestate (open/closed
resources), conditional effects, proof across aliasing and suspension, contracts on properties,
generic contract substitution, contract inference and versioning. Do not promise arithmetic theorem
proving or automatic capability grants. A contract may prove possession of evidence, not mint
authority.

## References

- [Kotlin contract API](https://kotlinlang.org/api/core/kotlin-stdlib/kotlin.contracts/)
- [Kotlin callsInPlace](https://kotlinlang.org/api/core/kotlin-stdlib/kotlin.contracts/-contract-builder/calls-in-place.html)
- [Kotlin holdsIn](https://kotlinlang.org/api/core/kotlin-stdlib/kotlin.contracts/-contract-builder/holds-in.html)
- [Kotlin 2.2.20 extended contracts](https://kotlinlang.org/docs/whatsnew2220.html)
- [Kotlin control and data-flow analysis](https://kotlinlang.org/spec/control--and-data-flow-analysis.html)
- [TypeScript narrowing](https://www.typescriptlang.org/docs/handbook/2/narrowing.html)
- [TypeScript assertion functions](https://www.typescriptlang.org/docs/handbook/release-notes/typescript-3-7.html)
- [Scala by-name parameters](https://docs.scala-lang.org/tour/by-name-parameters.html)
- [Swift attributes](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/attributes/)
