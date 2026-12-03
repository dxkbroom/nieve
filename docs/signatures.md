# Callable signatures and overload resolution

Companion to `callables.md`, `errors.md`, `operations.md`, `attributes.md` and `code_objects.md`.
This document separates established direction from proposed specification. The grammar and ranking
algorithm below are candidates, not implemented language behavior.

## 1. Established foundation

The original callable source establishes a common function-like declaration grammar for `function`,
`attribute`, `loader`, and `searcher`; `macro` remains proposed. Overloading by arity, argument
labels, types and generic constraints is core. Runtime value guards are distinct from static
selection. The expanded callable source adds expression blocks, pipelines and semantic tooling. This
document retains those commitments and develops the previously open questions rather than replacing
them.

Partial application and composition derive a `function(...)` type without a new declaration. Hover
shows that type; see [callables](callables.md#derived-signatures). Defaults remain omitted from the
type even when a remaining defaulted parameter may still be left off at a later call.

## 2. Parameter declarations and calls

Preferred Swift-inspired grammar:

```nieve
function connect(host: String, port: Int = 443) -> Connection { /* ... */ }
function repeat<T>(_ value: T, times count: Int) -> List<T>
when T: Clone { /* ... */ }

connect(host: "example.org");
connect(host: "example.org", port: 8080);
repeat("snow", times: 3);
```

| Declaration | External label | Internal binding |
|---|---|---|
| `host: String` | `host` | `host` |
| `times count: Int` | `times` | `count` |
| `_ value: T` | none | `value` |
| `self` | receiver; positional when unbound | `self` |

Proposed: arguments follow declaration order, labels must match, a positional argument cannot
silently fill a labelled slot, and defaults may be omitted without reordering remaining arguments.
Repeated external labels and destructuring parameters remain open. Variadics and spreading have
preferred directions described in section 10. A whole labeled argument may be written as
`label: default` to request the declared default. The label constrains applicability, and the
argument still counts as a default used for ranking. Defaults execute only for a selected callable;
their effects must be included in the call contract. Evaluation order is source order for supplied
arguments, then missing defaults in declaration order (proposal; dependencies between defaults need
specification).

Swift inspiration:

```swift
func repeatValue<T>(_ value: T, times count: Int) -> [T] {
    Array(repeating: value, count: count)
}
let values = repeatValue("snow", times: 3)
```

Adopt the external/internal distinction, not necessarily Swift's ranking rules or trailing-closure
exceptions. Kotlin's named arguments instead refer to declaration parameter names:

```kotlin
fun repeatValue(value: String, count: Int = 2) = List(count) { value }
val values = repeatValue(value = "snow", count = 3)
```

Nieve's separate internal names allow changing implementation bindings without changing the caller's
vocabulary.

## 3. Overload family identity

A module owns ordinary function families; an operation owns a distributed family indexed by dispatch
type. Moving an implementation between files in the owning module should preserve its identity. An
overload has a distinct callable ID. Imports bind a family, not a guessed individual overload.

```nieve
#![scope::import(network, members: [connect])]
connect(host: "example.org");
connect(socket: socket_path);
```

The caller-visible shape includes external labels, parameter types, generic constraints and accepted
arities. Internal binding names, documentation and implementation bodies do not distinguish
overloads. Proposed: return types, thrown errors, requirements and suspension alone cannot
distinguish overloads. They remain part of the selected callable's contract. Contextual authority
must not silently select a different implementation.

## 4. Proposed static selection algorithm

1. Resolve the callee identity and visible family. For an operation, infer the first operand type
   and discover its visible implementation cluster.
2. Normalize pipelines and receiver calls into ordinary call arguments, preserving evaluation order
   and single evaluation.
3. Check argument labels, positions, arity and defaults without running defaults or argument code.
4. Infer generic substitutions, use expected types for lambdas where justified; typed literals
   determine their own type, and check static `when` constraints.
5. Discard incompatible candidates. Prefer a strictly more specific applicable signature; prefer
   exact matches over explicitly allowed conversions. A concrete signature can outrank an otherwise
   equivalent generic signature. The precise subtype/conversion and constraint implication rules
   remain open.
6. For operations, prefer fewer defaults among otherwise equivalent candidates. Include explicitly
   requested defaults in that count. Do not use declaration order, import order or package ownership
   as a hidden tie-breaker.
7. If no unique best candidate exists, diagnose ambiguity with candidate signatures, origin and
   suggested disambiguation. Never execute candidates to find the right one.
8. After selection, infer effects, check capability requirements and lower to the selected callable
   (or a guarded family).

Examples:

```nieve
function format(_ value: Int) -> String { /* ... */ }
function format(_ value: String, width: Int = 80) -> String { /* ... */ }
format(42);
format("hello", width: 20);
```

```nieve
function open(path: Path, mode: Mode = .Read) -> File { /* ... */ }
function open(path: Path, encoding: Encoding = .Utf8) -> TextFile { /* ... */ }
open(path: path); // ambiguous: both accept the same call shape
open(path: path, mode: .Read); // resolves File overload
```

Typed literals must follow `typed_literals.md`. Do not run multiple custom literal parsers as
overload probes. Ordinary numeric literals use their own default type; `#:` literals select their
family and non-defaulted generics explicitly. No expected-type-driven literal interpretation or
implicit numeric conversions. Contextual overload references, explicit conversions and generic
specificity need formal rules. Return type expectations may help infer generic variables and choose
a callable reference; do not introduce return-only overload families by implication.

## 5. Guards versus constraints

```nieve
function classify(_ value: Int) -> String
when less_than(value, 0) { "negative" }
function classify(_ value: Int) -> String
when equals(value, 0) { "zero" }
function classify(_ value: Int) -> String
when greater_than(value, 0) { "positive" }
```

Static selection chooses a signature/guarded group; runtime guards select a clause within it.
Arguments evaluate once. Proposed: guards are pure, non-suspending and non-throwing; identical
guarded clauses are invalid; an unguarded fallback is useful when exhaustiveness cannot be proven.
Clause ordering, guard overlap and failure for non-exhaustive groups remain undecided. Do not infer
exhaustive arithmetic partitions in arbitrary user code.

Elixir inspiration:

```elixir
def classify(n) when n < 0, do: :negative
def classify(n) when n == 0, do: :zero
def classify(n) when n > 0, do: :positive
```

Rust inspiration for static bounds:

```rust
fn duplicate<T>(value: T) -> (T, T)
where T: Clone { (value.clone(), value) }
```

## 6. Rich callable types

`Function<A, B>` is inadequate as the canonical surface representation: labels, generic binders and
effects matter. A function type reuses a bodyless signature with the word `function`. Parentheses
are a parameter list, not grouping. There is no short `(Int) -> Int` form.

External labels are part of the type. Local binding names are not. Defaults are not part of the
type: `connect(host: String, port: Int = 443)` inhabits `function(host: String, port: Int) -> ...`.
Calling the original declaration may omit `port`; calling through a function value must pass every
slot the type lists.

```nieve
type Connector = function(host: String, port: Int) -> Connection throws NetworkError;
type Transform<T, U> = function(_ value: T) -> U;
type Errors = NetworkError | Timeout;
```

How requirements are written in a function type is still open; do not write them here. Generic
function values such as a parameterized `Decoder` are more demanding than monomorphic closures;
rank, instantiation and ABI support are open. Suspension syntax is also open; a callable type must
track it independently of whether calls require `await`.

```nieve
function connect(host: String, port: Int = 443) -> Connection throws NetworkError {
    // ...
}

let connect_remote: Connector = connect;
connect_remote(host: "example.org", port: 443);
```

Swift function declarations have labels, but Swift function *types* erase those labels and do not
preserve declaration defaults. Nieve keeps labels on the type and omits defaults:

```swift
func connect(host: String, port: Int = 443) -> String { host }
let f: (String, Int) -> String = connect
let result = f("example.org", 443)
```

```nieve
function connect(host: String, port: Int = 443) -> String { host }
let f: function(host: String, port: Int) -> String = connect;
let result = f(host: "example.org", port: 443);
```

Internal names, concrete default expressions, docs, source spans and declaration identity belong to
descriptors, not structural type equality. External labels affect which calls are legal and are
preserved so invocation through a value retains the same syntax. Whether an unlabeled positional
adapter can be inferred is open; explicit adapters are safer. UFCS was considered and rejected.

Kotlin inspiration for receiver and suspension types:

```kotlin
val action: String.(Int) -> String = { count -> repeat(count) }
val task: suspend (String) -> Int = { it.length }
```

A bound receiver reference can erase its receiver slot; an unbound method reference includes it.
Neither should lose remaining argument labels or effects.

## 7. Callable compatibility

Candidate rule: a value assigned to a callable type must accept every call admitted by that type and
deliver its promised result/effects. Parameter contravariance and result covariance are possible
where Nieve's subtyping supports them. External labels must match; an implementation with additional
defaultable parameters may be adaptable, but not silently assumed ABI-compatible. A required slot
cannot replace a defaultable slot. Actual typed errors and contextual requirements must not exceed
the promised sets; a suspending callable cannot satisfy a non-suspending contract. Receiver
mutability and ownership remain undecided.

An overload family is not automatically one function value. A target type may select one compatible
overload, or a future explicit callable-interface type could represent several signatures.
Reflection descriptors are distinct from invocable values.

## 8. Tooling and host contracts

A callable descriptor records identity, kind, owner, source span, documentation, parameters
(external/internal names, type, passing mode, default descriptor), generic constraints, guards,
successful return, typed errors, requirements and suspension. An operation descriptor refers to many
such descriptors. The analyzer exposes the selected overload, inferred substitutions, defaults,
effects and origin for hover, inlay hints, signature help and go-to-definition.

Host-provided signatures use the same rules. Never let native callbacks bypass declared
requirements. Versioning a label or required parameter is a compatibility change; adding overloads
or defaults may introduce ambiguity. The analyzer should explain conflicts and support package/API
comparison.

## 9. Open questions

Formal ranking and conversion lattice; generic constraint subsumption; source-aware literal overload
ranking; precise variadic matching and spreading; trailing closure label omission; first-class
polymorphic functions; callable type variance; receiver ownership; default ABI and effects; guard
ordering and exhaustiveness; overload-family values; separate compilation and incremental
invalidation.

## References

- [Swift functions](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/functions/)
- [Swift types](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/types/)
- [Kotlin functions](https://kotlinlang.org/docs/functions.html)
- [Kotlin function types and lambdas](https://kotlinlang.org/docs/lambdas.html)
- [Rust trait implementations](https://doc.rust-lang.org/reference/items/implementations.html)
- [Elixir patterns and guards](https://hexdocs.pm/elixir/patterns-and-guards.html)

## 10. Variadics, evaluation conventions and generic invocation (new preferred directions)

```nieve
function sum(_ values: variadic Int) -> Int;
function and(_ conditions: variadic lazy Bool) -> Bool;
function repeat(times count: Int, _ body: deferred Unit) -> Unit;
```

Cardinality and evaluation are independent signature dimensions. `T` is eager; `deferred T`
implicitly wraps an expression in a repeatedly invocable thunk; `lazy T` wraps it in a memoized
thunk; `function() -> T` requires an explicit callable. In the body, deferred and lazy arguments are
invoked with `value()`, never implicitly forced by reading the binding. See `bindings.md` for
failure, cancellation and concurrency policies. These conventions are caller-visible type
information. Reject overloads that differ solely in evaluation convention initially: otherwise
selection itself could determine whether an argument runs. Do not force an expression during
candidate discovery.

```nieve
function transform(inputs: variadic Path, outputs: variadic Path,
    overwrite: Bool = false) -> Unit;
transform(inputs: "a.txt", "b.txt", outputs: "a.json", "b.json");
```

Adopt Swift-inspired multiple variadic groups, delimited by external labels. The precise grammar for
empty groups and omitted following parameters is open. Prefer fixed arity over variadic when
otherwise equally specific. Do not silently prefer a less compatible fixed overload. A trailing
closure can delimit a final callable argument, but the rule must be explicit and must not
ambiguously consume an `if` body.

```nieve
sum(...numbers);
numbers |> sum(..._);
let values = [0, ...numbers, 4];
let settings = [...defaults, ...overrides];
```

Spreading is structural syntax, not computational operator overloading. The ellipsis is illustrative
but preferred. Sequence spreading supplies elements, mapping spreading supplies entries;
duplicate-key policy is a collection-design question. Spreading a runtime mapping into labelled
arguments is not automatically legal; typed argument packs must preserve labels, order, types and
evaluation conventions. For runtime-length sequences, only select signatures that accept a
runtime-length pack (or whose length is statically proven). Do not silently evaluate an entire lazy
argument pack eagerly; spreading precomputed values and spreading thunks are distinct. Heterogeneous
generic packs and signature forwarding are desired research directions, not finalized grammar.

Swift examples:

```swift
func configure(inputs: String..., outputs: String...) {}
configure(inputs: "a", "b", outputs: "c")
func pack<each T>(_ values: repeat each T) -> (repeat each T) {
    (repeat each values)
}
```

Swift supports multiple labelled variadics and generic packs, but not general array-to-variadic
spreading. Kotlin and JavaScript provide spreading:

```kotlin
fun sum(vararg values: Int) = values.sum()
val values = intArrayOf(1, 2, 3)
sum(*values)
```

```typescript
function pack<T extends unknown[]>(...values: T): T { return values; }
const values = pack(42, "snow", true);
```

Scala by-name and Swift autoclosure comparison:

```scala
def twice(value: => Int): Int = value + value
```

```swift
func twice(_ value: @autoclosure () -> Int) -> Int { value() + value() }
```

Take implicit thunk construction and explicit invocation in the callee, not Scala's implicit forcing
on read. Lazy memoization is a separate convention, not an inherent property of autoclosures.

Generic invocation uses `decode<User>(source)`, and declarations put type parameters after the name,
as in `function decode<T>`. Nieve uses named comparisons. Calls and type positions accept nested
generic applications. Specialized callable references without a call and compile-time generic
arguments remain proposals.

Contracts are additional semantic guarantees that may be retained by rich callable types; see
`contracts.md`. Apply only verified/trusted guarantees after overload selection. IDE hints should
show evaluation conventions, inferred effects, and refinement information.

Additional references:
[Swift multiple variadics](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0284-multiple-variadic-parameters.md),
[Swift packs](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0393-parameter-packs.md),
[Swift multiple trailing closures](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0279-multiple-trailing-closures.md),
[Scala by-name](https://docs.scala-lang.org/tour/by-name-parameters.html),
[TypeScript variadic tuples](https://www.typescriptlang.org/docs/handbook/release-notes/typescript-4-0.html),
[Rust turbofish](https://doc.rust-lang.org/reference/glossary.html#turbofish).

## 11. Effect and requirement-set parameters

Preferred candidate: `effect E` binds a compile-time effect set; `requirements R` binds a set of
declaration identities. These are distinct from type generics. The complete kind grammar, inference
and constraints are unresolved. `when` may constrain kinds (e.g. E: NonSuspending), rather than
declaring effect variables implicitly.

```text
function provide<T, requirements R, effect E>(
    _ context: Context<R>,
    _ action: function() -> T effects E,
) -> T
effects satisfy(E, R);

function try<T, effect E>(
    _ action: deferred T effects E,
) -> Result<T, errors_of(E)>
effects without_errors(E);
```

`deferred T` in these signatures is an internal analyzer convention, not source syntax. Callers
write `try(parse_int(input))` or `try { parse_int(input) }`; they do not write `deferred`.

These are intrinsic signatures. Userland higher-order functions may propagate or transform effects
with verified implementation evidence. The first signature subtracts contextual dependencies but
preserves other effects, including context construction and pending lifecycle obligations; the
second handles immediate expected failure only, with compound error policy unresolved. Effects of
default arguments and deferred/lazy bodies must not be erased. Explicit callbacks retain labels,
return type and effects. Overload matching must distinguish callable arity (e.g. the one- and
two-argument finalizers of using). Constraint grammar for Finalizable and effects of its selected
implementation remain open. See effects.md and resources.md.

```text
function load_report() {
    benchmark { repository().generate_report() }
}

// Inferred (assuming benchmark uses clock and logger):
// suspend function load_report() -> Report
// throws RepositoryError
// requires repository, clock, logger;
```

A callable descriptor should include semantic-reference parameter kinds, optional requirements and
ownership of latent effects, in addition to existing label/evaluation/default metadata. A full
reserved-keyword inventory is not established.

### Explicit literal signatures

Literal callables share labels, defaults, overloads and generic constraints with other callable
kinds, but may receive source-aware `TextLiteral`, `IntegerLiteral` or `FloatLiteral` parameters.
The result is determined independently of the surrounding expected type. See
[typed literals](typed_literals.md). `widen<Target>(value)` is a preferred intrinsic, with source
type inferred and target explicit; see [numeric types](numeric_types.md).
