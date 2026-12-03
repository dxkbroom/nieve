# Semantic contracts and flow analysis

Companion to `signatures.md`, `callables.md`, `operations.md`, `errors.md`, `attributes.md` and
`bindings.md`. Contracts are a preferred foundational feature. The attribute spellings, proof rules
and host ABI are proposals, not implemented semantics.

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

## 2. Representation and phase separation

Prefer attributes consistent with `attributes.md`. `nv::contract` and the short alias `contract` are
proposed. An attribute produces a typed contract descriptor referring to parameter identities,
result conditions and restricted predicates. It must not evaluate runtime arguments at compile time.
In the examples below `value`, `returned(true)` and `is<String>(value)` inside attributes stand for
symbolic references and predicate expressions, not ordinary compile-time calls on runtime values.
The exact quotation/binding mechanism is unresolved.

```nieve
#[contract::implies(
    when: returned(true),
    condition: is<String>(value),
)]
function is_text(_ value: Any) -> Bool {
    is<String>(value)
}
```

The analyzer verifies the declared guarantee before exporting it. Imported contracts are
materialized semantic metadata, not source macros. Store parameter IDs rather than internal names in
normalized descriptors so renaming does not change contract identity.

## 3. Outcomes and refinements

```nieve
function process(_ value: String | Int) {
    if is<String>(value) {
        print(uppercase(value));
    } else {
        print(add(value, 1));
    }
}
```

`is<T>(value)` is a named type test, not infix syntax. The intrinsic recognizes actual
runtime-representable types; erased generic arguments cannot magically be tested. Exact runtime type
information is an open design. True branch refinement intersects the prior type with T; false branch
excludes T only when the predicate is known to be a complete test. A one-way implication does not
prove its converse. A user predicate that recognizes only some strings must not narrow the false
branch to non-strings.

```nieve
#[contract::implies(
    when: returned_normally(),
    condition: is<User>(value),
)]
function require_user(_ value: Any) -> Unit throws InvalidUser {
    require(is<User>(value), otherwise: InvalidUser());
}

require_user(value);
print(value.name);
```

Normal continuation excludes escaping typed failures, cancellation and defects. Capturing a failure
as a Result changes this: a successful return from `capture` does not imply its operand succeeded.
Refinements apply only to stable bindings/locations. Mutation, aliasing, escaped references,
callbacks and suspension may invalidate facts. A mutable object field is not stable merely because
its containing binding is `let`.

## 4. Invocation and conditional contracts

```nieve
#[contract::calls_in_place(action, count: .ExactlyOnce)]
function execute(_ action: function() -> Unit) -> Unit {
    action();
}

let result: Int;
execute { result = 42; };
print(result);
```

`ExactlyOnce`, `AtMostOnce`, `AtLeastOnce`, `Unknown` describe invocation counts. Define count
guarantees on normal completion initially; exceptional paths and completion vs entry into a callback
require separate semantics. Calls-in-place also restricts escaping; storing the callback or starting
unjoined background work is incompatible. Definite initialization requires the callback actually
initializes the binding on all its normal paths, and that no incompatible writes or escapes occur.

```nieve
#[contract::calls_in_place(action, count: .AtMostOnce)]
#[contract::holds_in(action, condition: condition)]
function when_true(_ condition: Bool, _ action: function() -> Unit) {
    if condition { action(); }
}

when_true(is<User>(value)) {
    print(value.name);
};
```

The contract must map facts about the caller expression to the callback's entry environment. It must
account for changes to captured values between evaluating the condition and invoking the callback.
Concurrency, non-escaping, sequential execution and resource lifetime guarantees are extensions to
explore, not established Kotlin features or Nieve guarantees.

## 5. Short-circuit operations

```nieve
#[contract::short_circuit(arguments: conditions, continue_when: true)]
function and(_ conditions: variadic lazy Bool) -> Bool {
    for condition in conditions {
        if not(condition()) { return false; }
    }
    true
}

if and(is<User>(value), value.active, has_permission(value.id)) {
    process(value);
}
```

Each successive argument is evaluated only after previous arguments return true. For `or`, continue
after false. The contract must describe evaluation order, count, and outcome relationship; `lazy`
alone does not establish any of those relationships except memoization. Analyze deferred argument
bodies under accumulated facts only where verified. A dynamically spread pack may not provide the
same per-expression refinement information. Do not infer requirements away merely because an
argument might be skipped; conservatively track possible errors, suspension and capabilities.

## 6. Assertions, requirements and assumptions

```nieve
assert(is<User>(value), message: explain(value));
require(is<User>(value), otherwise: InvalidUser());
```

Preferred: `assert` checks an invariant and fails as a defect; `require` checks expected validation
and throws the supplied typed error. Messages and errors can be lazy. Both establish their condition
on normal return. A release build must not remove checks on which safety depends. `assume` is a
candidate restricted to trusted compiler/host boundaries: an unchecked assertion must never permit
untrusted guest code to violate type or memory safety. Consider a checked assumption for ordinary
code instead. Diagnostic data is separate from rendering, consistent with `errors.md`.

## 7. Verification and inference

Use a small proof vocabulary rather than arbitrary user predicates interpreted as axioms. Analyze a
callable CFG with abstract states: possible types, initialization counts, callback invocation count
intervals, escape information and stable propositions. Join states conservatively. For instance,
conditional invocation produces count [0,1], not [1,1]. Loops and recursion may require widening;
unknown facts are not proven. Verify every normal return against implications, and every callback
invocation against entry requirements. Reject an unsupported explicit guarantee rather than silently
trusting it.

```nieve
#[contract::calls_in_place(action, count: .ExactlyOnce)]
function invalid(condition: Bool, _ action: function() -> Unit) {
    if condition { action(); }
}
```

Expected diagnostic: `contract.invocation_count`, with the declaration and omitted path labelled,
and a suggestion to use `.AtMostOnce` or invoke on the missing path. This uses the shared
Miette-inspired diagnostic model.

Infer useful contracts for local functions where feasible. Exported inferred contracts become API
dependencies; prefer explicit verified contracts for stable public guarantees. Separate verified
guest contracts, inferred contracts and trusted native contracts. A host is responsible for its
claims; the VM still enforces runtime safety and capability restrictions.

## 8. Callable types and compatibility

```nieve
type Executor =
    #[contract::calls_in_place(action, count: .ExactlyOnce)]
    function(_ action: function() -> Unit) -> Unit;
```

Experimental type-attribute placement. A callable assigned to this type must provide at least the
promised guarantee, not just matching parameter types. Contract references normalize to slot
identities. More guarantees can satisfy weaker guarantees; stronger preconditions cannot silently
replace weaker ones. If a contract is erased when converting to a less precise callable type,
callers may no longer rely on it. Overload resolution must select a callable before applying its
contracts; avoid circular selection based on unverified facts.

## 9. Host and tooling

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

## 10. Deferred research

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
