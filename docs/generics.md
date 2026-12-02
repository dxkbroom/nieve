# Generics, kinds and variance

Nieve uses square brackets for generic parameter declarations and generic arguments,
Kotlin-inspired placement of generic parameters before callable names, and
Scala-inspired declaration-site variance.

The first implementation covers generic functions. The type and trait designs
below describe further proposals.

## Generic functions in the checker

Declare a type parameter before the function name. A call can supply types in
brackets or let the checker infer them from the value arguments. Each occurrence
of the same type parameter must agree. Use an explicit type argument when the
call arguments provide no type for that parameter.

The [cold-chain handoff example](../examples/packages/cold_chain/README.md)
uses one review rule for temperature readings and seal inspections. Run
`nieve check examples/packages/cold_chain` to check the whole package.

## Generic syntax

Generic parameters follow the name of a type declaration and precede the name of a
function declaration. Generic arguments follow the name being instantiated.

```nieve
function [T] prefer_verified(reported _reported: T, verified: T) -> T {
    verified
}

function dispatch_temperature(booking_reading: Int, calibrated_probe: Int) -> Int {
    prefer_verified[Int](reported: booking_reading, verified: calibrated_probe)
}
```

Proposed generic type declarations follow the same bracket convention.

```nieve
struct Box[T] {
    value: T
}
```

Type arguments and ordinary value arguments use distinct delimiters: `[]` and
`()`, respectively. Nested generic applications use the same grammar.

```nieve
List[User]
Map[String, List[User]]
Result[User, NotFound | PermissionDenied]
```

The preferred placement extends to other generic callable declaration kinds,
subject to their respective semantic contracts and final grammar.

```nieve
function [T, U, effect E, requirements R] map(...) {
    // ...
}
```

The effect and requirement parameter kinds are existing design directions; their
complete syntax and semantics belong to the effect and requirement specifications.

Square-bracket application can overlap syntactically with indexing, as in
`items[index]` and `decode[User](data)`. The parser and semantic resolver must
resolve this consistently. The exact representation and disambiguation rules
remain open; the syntax choice does not by itself eliminate ambiguity.

## Subtyping and constraints

Subtyping describes substitutability between types. `A <: B` means that `A` is a
subtype of `B`. Subtyping does not require class inheritance. It may arise from
union types, nullability, structural relationships or other rules established by
the type system.

For example, assuming ordinary union subtyping:

```nieve
type ReadError = NotFound | PermissionDenied
type IoError = ReadError | DiskFull | Timeout
```

Every `ReadError` is also an `IoError`, so `ReadError <: IoError`.

Nieve retains `when` as the preferred constraint clause. Trait conformance and
subtyping are distinct concepts; the proposed syntax preserves that distinction.

```nieve
function [T] clone(_ value: T) -> T
when T: Clone {
    return value.clone()
}

function [T] report(_ error: T)
when T <: IoError {
    // ...
}
```

| Syntax | Meaning | Status |
| --- | --- | --- |
| `T: Clone` | Trait conformance | Preferred direction |
| `T <: U` | Upper type bound: `T` is a subtype of `U` | Proposed |
| `T >: U` | Lower type bound: `T` is a supertype of `U` | Proposed |
| `when` | Generic constraints and value guards | Preferred direction |

Type bounds include equality. Trait conformance does not automatically imply
subtyping between concrete types and trait-object types. The relationship between
traits, conformance, existential types and coercions remains to be specified.

## Declaration-site variance

Variance describes how a subtyping relationship propagates through a generic type
constructor. For `A <: B`:

| Declaration | Variance | Induced relationship |
| --- | --- | --- |
| `F[+T]` | Covariant | `F[A] <: F[B]` |
| `F[-T]` | Contravariant | `F[B] <: F[A]` |
| `F[T]` | Invariant | Neither direction follows solely from `A <: B` |

Nieve prefers explicit `+` and `-` annotations on type parameters at their
site of declaration, rather than Kotlin's `out` and `in` keywords. Unmarked
parameters are invariant by default under the proposed explicit model.
Variance markers are declaration annotations, not ordinary type arguments.

```nieve
trait Producer[+T] {
    function get() -> T
}

trait Consumer[-T] {
    function accept(_ value: T)
}

trait Container[T] {
    function get() -> T
    function set(_ value: T)
}
```

A producer of a narrower type can satisfy a contract that promises a broader
type. A consumer of a broader type can satisfy a contract that accepts a narrower
type. A container that both accepts and produces a type normally cannot change
that type in either direction safely.

### Covariance: typed errors

An immutable result can expose narrower error types where broader errors are
permitted.

```nieve
enum Result[+T, +E] {
    Ok(T)
    Err(E)
}

function read_config() -> Result[Config, ReadError] {
    // ...
}

let result: Result[Config, IoError] = read_config()
```

This assignment is safe because the result can only expose errors already
permitted by `IoError`. The example concerns the value-level `Result` type, not
a decision about the syntax or representation of callable error effects.

### Contravariance: event handlers

```nieve
type InputEvent = KeyboardEvent | MouseEvent

trait EventHandler[-T] {
    function handle(_ event: T)
}

function on_keyboard(_ handler: EventHandler[KeyboardEvent]) {
    // ...
}

let input_logger: EventHandler[InputEvent] = ...
on_keyboard(input_logger)
```

The logger accepts every input event, so it can also handle every keyboard event.
The reverse substitution is not safe because a keyboard-only handler cannot
necessarily handle mouse events.

### Invariance: mutable repositories

```nieve
type Entity = User | Product

trait Repository[T] {
    function find(_ id: Int) -> T?
    function save(_ value: T)
}

let users: Repository[User] = ...
let entities: Repository[Entity] = users // Invalid
```

If this assignment were permitted, `entities.save(Product())` could write a
product into a user repository. The reverse substitution could violate the return
contract of `find`.

Separating the interfaces permits safe variance:

```nieve
trait Reader[+T] {
    function find(_ id: Int) -> T?
}

trait Writer[-T] {
    function save(_ value: T)
}
```

## Function type variance

Ordinary function types are proposed to be contravariant in their input types and
covariant in their output types, subject to compatibility of the rest of their
signature, including effects and requirements.

```nieve
let handler: (InputEvent) -> ReadError = ...
let keyboard_handler: (KeyboardEvent) -> IoError = handler
```

The supplied function accepts every keyboard event and only returns errors
permitted by the expected return type.

## Algebraic data types and concurrency

The following declarations illustrate how variance can apply to immutable sum
types and the Kotlin-inspired concurrency abstractions under exploration.

```nieve
enum Option[+T] {
    Some(T)
    None
}

enum Result[+T, +E] {
    Ok(T)
    Err(E)
}

trait Flow[+T] {
    // ...
}

trait Deferred[+T] {
    function await() -> T
}

trait SendChannel[-T] {
    function send(_ value: T)
}

trait ReceiveChannel[+T] {
    function receive() -> T
}

trait Channel[T] {
    function send(_ value: T)
    function receive() -> T
}
```

These are examples of variance contracts, not finalized standard library or
concurrency APIs. Suspension, errors, cancellation and contextual requirements
are omitted for clarity.

## Lower bounds and immutable collections

A covariant immutable collection cannot accept an arbitrary `T` in a consuming
position. A method can instead introduce a new parameter that permits widening
the element type of the returned collection.

```nieve
trait List[+T] {
    function get(_ index: Int) -> T

    function [U] append(_ value: U) -> List[U]
    when U >: T
}
```

```nieve
let keys: List[KeyboardEvent] = ...
let inputs = keys.append[InputEvent](mouse_event)
```

The returned collection has type `List[InputEvent]`; the original collection
retains its narrower type. This assumes the proposed lower-bound syntax and an
immutable collection implementation.

## Higher-kinded parameters

Higher-kinded types abstract over type constructors rather than only fully applied
types. A parameter `T` represents a type; a parameter `F[_]` represents a type
constructor accepting one type argument. This notation is a proposal.

```nieve
trait Functor[F[_]] {
    function [A, B] map(
        _ value: F[A],
        _ transform: (A) -> B
    ) -> F[B]
}
```

`F` could be `List`, `Option`, or another compatible unary type constructor.
The `map` operation changes the inner type while preserving the constructor.
A lawful functor also obeys identity and composition laws; the signature alone
does not establish these laws.

| Expression | Conceptual kind |
| --- | --- |
| `Int` | `Type` |
| `List[Int]` | `Type` |
| `List` | `Type -> Type` |
| `Result` | `(Type, Type) -> Type` |
| `Functor` | `(Type -> Type) -> Type` |

Type aliases can adapt a multi-parameter constructor to a unary constructor:

```nieve
type Fallible[T] = Result[T, IoError]
```

Passing `Fallible` to a higher-kinded parameter and supporting anonymous type
lambdas remain proposed capabilities, not established grammar.

Variance constraints on higher-kinded parameters are also exploratory:

```nieve
trait CovariantFunctor[F[+_]] {
    // ...
}
```

Here `F[+_]` would require a constructor covariant in its argument. The syntax,
kind checking and compatibility rules remain to be designed.

## Compiler validation

The compiler should validate declared variance rather than treat it as an
unchecked assertion. For example:

```nieve
trait Box[+T] {
    function get() -> T

    function set(_ value: T) // Invalid: covariant T in a consuming position
}
```

Validation must consider nested generic applications and function types, not
merely whether a type appears in a parameter or return annotation. Mutable
storage and other operations that expose both reading and writing require
appropriate restrictions.

The shared semantic model should make generic parameter kinds, declared variance,
constraints and instantiated types available to the analyzer, compiler, and
language tooling. Diagnostics should identify the incompatible use of a generic
parameter rather than merely report an unexplained assignment failure.

## Effects and requirements

Variance is relevant to the existing effect and contextual requirement design.
A computation can generally substitute for another if it accepts compatible
inputs, produces a more specific result, permits fewer errors, and needs no
additional environmental dependencies.

The exact variance rules depend on the representation of effect and requirement
sets. In particular, a contravariant environment type (as in Scala's ZIO) is not
necessarily represented the same way as a set of named requirements ordered by
inclusion. This document does not establish an effect algebra or replace the
existing effect and context specifications.

## Design status

| Area | Status |
| --- | --- |
| Square-bracket generics | Preferred direction |
| Generic parameters before function names | Preferred direction |
| Declaration-site `+T` / `-T` variance | Preferred direction |
| Unmarked invariant parameters | Preferred direction in explicit model |
| Compiler validation of variance | Preferred direction |
| `when` constraint clause | Previously established direction |
| Upper and lower type bounds | Proposed |
| Higher-kinded parameters and kind system | Proposed |
| Variance constraints on higher-kinded parameters | Exploratory |
| Type lambdas and partial type application | Exploratory |
| Variance inference and use-site variance | Open |
| Generic argument vs. indexing disambiguation | Open |
| Full subtyping, trait and effect compatibility rules | Open |
| Generic function inference from value arguments | Implemented |
| Broader inference, specialization and runtime representation | Open |

The generic syntax used in older design documents may still use angle brackets
or place parameters after callable names. Those examples should be migrated when
the related documents are revised. This document does not modify them.
