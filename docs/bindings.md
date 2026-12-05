# Bindings, initialization and deferred computation

Companion to `callables.md`, `signatures.md`, `contracts.md`, `comptime.md` and `errors.md`. This
records preferred directions, not finalized memory or concurrency semantics.

## 1. Independent dimensions

Binding reassignment, mutation of a referenced value, initialization timing, evaluation strategy,
compile-time availability and ownership are independent. Do not conflate immutability with deep
freezing, or uninitialized state with an ordinary absent value. Nieve prefers explicit `Option<T>`
for domain absence, no universal null or undefined.

| Keyword | Preferred meaning |
|---|---|
| `const` | Compile-time determined, materializable value |
| `let` | Runtime binding initialized at most once |
| `var` | Runtime binding permitting reassignment |

```nieve
const MAX_RETRIES = 3;
let user = load_user(id);
var attempts = 0;
attempts = add(attempts, 1);
```

Module and local constants use `SCREAMING_SNAKE_CASE`. `const` establishes a compile-time context;
whether `#` is redundant inside it is unresolved. Do not silently imply runtime IO is allowed during
compilation. Compile-time capabilities, budgets, dependency tracking and materialization rules from
`comptime.md` apply.

## 2. Inspiration and decisions

Rust distinguishes immutable bindings, mutable bindings and constants:

```rust
const MAX_RETRIES: u32 = 3;
let user = load_user();
let mut attempts = 0;
attempts += 1;
```

Take the phase distinction and definite initialization, but use `var` rather than `let mut`, and
named arithmetic instead of compound assignment.

Swift separates `let` from `var`, and supports delayed stored property initialization:

```swift
let name = "snow"
var count = 0
struct Application {
    lazy var connection = connect()
}
```

Kotlin separates `val`, `var`, `const val`, late initialization and delegated lazy initialization:

```kotlin
const val MAX_RETRIES = 3
lateinit var connection: Connection
val database by lazy { connect() }
fun initialize() { connection = connect() }
```

`lateinit` means manual later assignment, not on-demand computation. It has restrictions and an
uninitialized read fails. Kotlin's `lazy` computes on access, with selectable thread-safety
policies; a failed initializer may be retried. Nieve should not adopt those policies accidentally.

JavaScript's `const` restricts reassignment but is not necessarily compile-time or deeply immutable:

```javascript
const config = await loadConfig();
config.port = 8080;
let count = 0;
```

Take familiar names, not JavaScript's interpretation of `const`.

Scala supports `lazy val` and by-name parameters:

```scala
lazy val connection = connect()
def twice(value: => Int): Int = value + value
```

Take the separate evaluation conventions, but prefer explicit invocation rather than evaluation
triggered by reading a name.

## 3. Definite assignment

Prefer ordinary uninitialized local declarations when the analyzer can prove assignment before use;
no `late` modifier is necessary for this case.

```nieve
let port: Int;
if development {
    port = 8080;
} else {
    port = 443;
}
print(port);
```

`let` accepts a first assignment only. `var` accepts further assignments. An uninitialized binding
cannot be read, captured by an escaping closure or passed as a value. The analyzer tracks definitely
uninitialized, definitely initialized and maybe initialized states at CFG joins. For immutable
bindings, track possible prior assignment as well: assigning after a join where one path initialized
the binding is invalid. Throwing paths do not reach the normal continuation. Loops require a
fixed-point analysis, not naive source counting.

```nieve
let port: Int;
if development { port = 8080; }
print(port); // rejected: not initialized on all reaching paths
```

Contracts allow initialization through non-escaping callbacks:

```nieve
let result: Int;
execute { result = 42; };
print(result);
```

The analyzer needs a verified exactly-once contract and must verify the assignment inside the
callback. See `contracts.md`. Concurrency, suspension and aliasing complicate the proof.

## 4. Late fields versus optional fields

Ordinarily constructors should establish all required fields before an object escapes. Optional
fields model legitimate domain absence:

```nieve
struct Application {
    connection: Option<Connection> = .None,
}
```

A candidate late field is different:

```nieve
struct Application {
    late let connection: Connection,
}
```

`late let` would permit one manual initialization after construction; `late var` would permit
subsequent reassignment. `late` is shorter and more compositional than Kotlin's `lateinit`. But what
proves initialization when methods are called in arbitrary order? An unchecked read is unacceptable.
Options include explicit typestate, checked reads with a specified defect or typed error, or library
cells. No late-field grammar is finalized.

Rust supplies useful library alternatives:

```rust
use std::cell::{OnceCell, LazyCell};
let connection = OnceCell::new();
connection.set(connect()).ok();
let cached = LazyCell::new(|| connect());
```

Rust also offers synchronized `OnceLock` and `LazyLock`. Their synchronization, retry and poisoning
semantics differ; they are inspirations, not a single behavior to copy.

```nieve
struct Application {
    connection: OnceCell<Connection>,
}
```

A cell can expose `get() -> Option<T>` and a checked initialization operation. This preserves a
fully initialized object containing an explicit stateful cell. Prefer investigating this library
model before privileged late fields. Ownership, mutation and synchronization APIs remain open.

## 5. Four evaluation conventions

| Convention | Caller supplies | Callee uses | Meaning |
|---|---|---|---|
| `T` | expression | `value` | eager value |
| `deferred T` | expression | `value()` | evaluate on every invocation |
| `lazy T` | expression | `value()` | evaluate on demand and memoize |
| `function() -> T` | explicit callable | `value()` | invoke callable normally |

Swift autoclosures automatically form thunks; Scala by-name parameters re-evaluate on use. Nieve
takes automatic wrapping at argument boundaries, but makes invocation explicit in the body. See
`signatures.md` for variadics and effects.

```nieve
function twice(_ value: deferred Int) -> Int {
    add(value(), value())
}
function twice_cached(_ value: lazy Int) -> Int {
    add(value(), value())
}
twice(generate_number());
twice_cached(generate_number());
```

`lazy` memoizes within a particular thunk instance, not globally across calls. Exact failure
behavior is open: cache a complete outcome, cache only success with retry, or provide separate
policies. Cancellation and reentrant evaluation need explicit treatment. Do not claim unconditional
at-most-once execution if failed attempts may retry.

## 6. Lazy and deferred bindings: syntax versus library types

Candidate syntax:

```nieve
lazy let database = Database.connect();
deferred let timestamp = Clock.now();
let connection = database();
let first = timestamp();
let second = timestamp();
```

This is consistent with the parameter model: reading a binding obtains the computation; parentheses
invoke it. It deliberately avoids Kotlin/Swift-style implicit property evaluation.

Alternative library model:

```nieve
let database = Lazy { Database.connect() };
let timestamp = Deferred { Clock.now() };
database();
timestamp();
```

These types implement `nv::op::call`. The latter model can avoid extra binding modifiers, retain
explicit thunk identity and expose policy-specific constructors. Parameter modifiers have a stronger
reason to exist in the language because they change how the caller's expressions are evaluated.
Binding modifiers may merely sugar ordinary construction. Preferred investigation: implement the
library model first and evaluate whether syntax adds genuine value. Neither syntax has been
finalized.

## 7. Runtime state and effects

Conceptual lazy state machine: Unforced -> Running -> Ready(value), or Failed/cancelled according to
policy. Reentrant forcing must not silently deadlock. A shared lazy value needs synchronization or a
rule preventing concurrent use; an asynchronous one needs coordination without blocking the VM. The
initial thunk captures a lexical environment, not the caller's entire ambient authority by default.
Requirements and errors associated with forcing must remain visible to the analyzer and enforced by
the host. A cached resource is not automatically owned by the binding; finalization is a separate
responsibility.

Deferred values may run many times and therefore repeat effects. Explicit callable values can accept
arguments and have independent identity. Decide capture by value/reference, escape rules, lifetime
and Send-like guarantees with the memory model. Never expose an uninitialized native slot as a guest
value.

## 8. Analyzer and host

Track binding IDs, phase, initialization state, reassignment permission, captured locations and
evaluation convention. IDE hints can distinguish initial assignment from reassignment and show
effects of `database()`. Diagnostics should label the declaration and the path that failed to
initialize a value. Host descriptors should describe whether a native value is callable and whether
it carries a memoized computation, without granting ambient capability access.

## 9. Writable places and destructuring

A writable place is a `var` local, a `var` parameter, `var self`, or a `var` field reached
through a writable place. Calls pass a writable place with `&` and require exclusive access
for that call. An escaping lambda can capture a local value by value. A `var` parameter can
only be captured by a lambda called in place. Collection storage has value semantics with
copy-on-write storage. See [mutation](reference/syntax/mutation.md).

An irrefutable `let` pattern can bind several parts of a value. A refutable pattern uses
`let ... else` with a diverging alternative. The names enter scope after that statement
succeeds. See [local bindings](reference/syntax/let.md#destructuring-and-conditional-binding).

The const/compile-time relationship, late-field reads, typestate, lazy failure and cancellation,
concurrency and reentrancy, lazy and deferred bindings, and resource ownership remain open.

## References

- [Kotlin properties](https://kotlinlang.org/docs/properties.html)
- [Kotlin delegated properties](https://kotlinlang.org/docs/delegated-properties.html)
- [Swift properties](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/properties/)
- [Scala by-name parameters](https://docs.scala-lang.org/tour/by-name-parameters.html)
- [Rust OnceCell](https://doc.rust-lang.org/std/cell/struct.OnceCell.html)
- [Rust LazyCell](https://doc.rust-lang.org/std/cell/struct.LazyCell.html)
- [Rust OnceLock](https://doc.rust-lang.org/std/sync/struct.OnceLock.html)
- [Rust LazyLock](https://doc.rust-lang.org/std/sync/struct.LazyLock.html)

## Explicit typed literal initializers

A `let`, `var` or `const` directly initialized by `#:` must not declare a binding type annotation,
even if it matches the literal result. The analyzer reports an error. Other expressions and
uninitialized bindings may still have annotations. To deliberately abstract a value to a broader
compatible type, use the intrinsic `widen<Target>(value)`.

```text
let port = #:UInt16(8080);
let invalid: UInt16 = #:UInt16(8080); // Error
var address = widen<UInt16 | String>(#:UInt16(8080));
```

See [typed literals](typed_literals.md) and [numeric types](numeric_types.md).
