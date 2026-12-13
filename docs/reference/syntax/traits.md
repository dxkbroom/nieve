---
id: nv::syntax::traits
aliases: [trait, traits, effects, suspend, when]
title: Traits and effects
description: Share callable signatures across types and describe their effects.
---

A trait names methods, associated types, and associated effects. An `impl Trait for Type`
provides the method bodies and chooses the associated items. [Operations](operations.md) use the
same `impl ... for` form; the checker decides from what the path names, so a trait implementation
is any block whose subject resolves to a trait.

A trait method may end with `;` (required on every impl) or with a default body in braces. An
impl that omits a method with a default uses that body. An impl may still override it.

```nieve
trait Counted {
    function size(self) -> Int;
    function is_empty(self) -> Bool {
        nv::op::equals(self.size(), 0)
    }
}
```

```nieve
trait Source<T> {
    effect Read;
    function read(var self) -> T effects Read;
}

struct Counter {
    var value: Int,
}

impl Source<Int> for Counter {
    effect Read = ;

    function read(var self) -> Int {
        self.value = add(self.value, 1);
        self.value
    }
}
```

A method in an implementation can have fewer effects than its trait method allows. The clause
`effect Read = ;` chooses the empty effect set. A trait method with no effect clause allows
neither errors nor suspension.

Use `type Name: Bound;` to declare an associated type with a trait bound. In the implementation,
choose its type with `type Name = Type;`. An associated type can also be declared without a bound.

## Derived conformances

An empty implementation of `nv::op::Equatable` or `nv::op::Hashable` for a concrete
struct or enum asks the bundled template to supply its methods.

```nieve
struct GridKey {
    column: Int,
    row: Int,
}

impl nv::op::Equatable for GridKey {}
impl nv::op::Hashable for GridKey {}

function tile_names() -> HashMap<GridKey, String> {
    [GridKey(column: 2, row: 6): "saved"]
}
```

The equality template compares each struct field, or the enum variant and its payload.
`Hashable` declares `hash(self, into var hasher: Hasher)`: a value writes the parts its equality
compares into an `nv::op::Hasher`. The hashing template writes each field, and the active variant
for enum values, into the hasher. `nv::op::hash_of(value)` hashes one value with a fresh hasher.
Deriving `Hashable` requires an `Equatable` conformance and fields that implement `Hashable`.
A field that fails the template's requirements is named in the diagnostic at the impl.

`Display` and `Debug` from `nv::text` describe how a value reads as text. An empty
`impl Debug for T {}` derives `Debug` for a struct or enum from its fields, and
`#[debug::redact]` on a field shows `<redacted>` in its place. `Display` has no derive; write it
by hand. See [text types](text.md#display-and-debug).

Trusted library templates use `#[derive::template]` on a generic implementation. The checker
evaluates reflected field and variant lists during specialization and type-checks each loop
iteration with a compile-time member binding. The derive design uses typed reflection and
excludes token macros.

## Forwarding associated effects

An `impl` may set an associated effect to another type's projection, such as `I::Next`. Callers
of the impl then see those effects; an empty `effect Next = ;` still rejects bodies that exceed
it.

```nieve
impl<T, I> Iterator<T> for Wrap<T, I> when I: Iterator<T> {
    effect Next = I::Next;
    function next(var self) -> Option<T> {
        self.inner.next()
    }
}
```

## Generic bounds

A `when` clause can require a trait on a type parameter. Use `T::Item` for an associated type
and `effects T::Read` to propagate an associated effect.

```nieve
function read<S>(_ var source: S) -> Int effects S::Read when S: Source<Int> {
    source.read()
}
```

For an associated effect, `NonSuspending` requires that it cannot suspend, and `Infallible`
requires that it cannot throw.

## Trait-typed values

A trait can describe a value whose concrete type is chosen by the caller. A call through that
type uses the selected implementation. The associated effects of a trait-typed value default
to the empty set. Use labeled arguments to select associated items, for example
`Source<String, Read: suspend throws Offline>`.

## Effect parameters

Declare `effect E` alongside a callable's type parameters. A callback parameter
with `effects E` supplies the effect argument. Use `effects E` on the outer callable
to forward the callback's suspension and errors.

```nieve
function run<T, effect E>(_ action: function() -> T effects E) -> T effects E {
    action()
}
```

A call such as `run { read() }` infers the effect argument from the lambda.
A named callback can supply its inferred effects as well. Use `errors_of(E)` in a
type to project the union of the errors, or `effects without_errors(E)` to keep
suspension after handling all the errors. This is how `try` returns an error as part
of a `Result`. See [errors and outcomes](errors.md#try-and-try_report).

## Suspension

Use `effects suspend` to allow suspension, or `effects suspend throws Offline` to allow both
suspension and the named error. Calls to suspending functions use ordinary call syntax. A plain
`throws` clause limits which errors a function can throw and leaves suspension to inference.
An `effects` clause limits both. Constants and parameter defaults cannot suspend.

The prelude exposes `Iterator<T>` and `Iterable<T>` from `nv::iter`. Both work with
[`for`](loops.md#iterate-with-for).
