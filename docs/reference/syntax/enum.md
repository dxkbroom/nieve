---
id: nv::syntax::enum
aliases: [enum]
title: Enum declarations
description: Declare variants and construct them with a type name or a leading dot.
---

An enum declares a named type with a closed set of variants. Separate variants with commas,
including a trailing comma, the same way [structs](struct.md) separate fields. A variant may be a
unit, a single positional payload, or named fields.

```nieve
pub enum Color {
    Red,
    Green,
    Blue,
}

pub enum Slot<T> {
    Empty,
    Filled(T),
}

pub enum Event {
    Moved { x: Int, y: Int },
}
```

Import a public enum with `types:`, the same selector used for structs.

## Construction

Write the type name, `::`, and the variant. A unit variant has no parentheses. A positional payload
is one unlabeled argument. Named fields use labeled arguments, not braces at the value site.

```nieve
function paint() -> Color {
    Color::Blue
}

function occupied() -> Slot<Int> {
    Slot::Filled(7)
}

function step() -> Event {
    Event::Moved(x: 0, y: 1)
}
```

When the expected type is already known, write a leading-dot shorthand. Expected type is known in a
return type, a `let` annotation, a parameter or argument, a struct field, a `throw` whose error
type is known, and an `if` branch whose result type is known.

```nieve
function vacant() -> Slot<Int> {
    .Empty
}

function filled() -> Slot<Int> {
    .Filled(7)
}

function tagged(_ flag: Bool) -> Slot<String> {
    if flag {
        .Filled("yes")
    } else {
        .Empty
    }
}
```

Without an expected type, the shorthand is an error. Use the qualified form instead. A unit variant
still needs a type argument or annotation when the enum is generic:

```nieve
function inferred() -> Slot<Int> {
    let value = Slot::Filled(7);
    value
}

function needs_annotation() -> Slot<Int> {
    let nickname: Slot<Int> = .Empty;
    nickname
}
```

`let nickname = .Empty` cannot infer `T`. A payload of the wrong type is an argument-type error. An
unknown variant is `nv::semantic::unknown_variant`.

## Variants as function values

A payload variant used where a matching `function(...)` type is expected is a constructor
function. `Option::Some` has type `function(_ value: T) -> Option<T>`, so it can be passed to
`map` and similar callbacks. Named-field variants need the same labels as a construction call.
Unit variants stay values; they are not zero-argument functions.

```nieve
function nest(_ value: Option<Int>) -> Option<Option<Int>> {
    value.map(Option::Some)
}

function nest_lambda(_ value: Option<Int>) -> Option<Option<Int>> {
    value.map({ x -> .Some(x) })
}
```

Leading-dot shorthand inside a callback whose return type is still being inferred may resolve
through the bundled `Option` and `Result` variants (`Some`, `None`, `Ok`, `Err`). Other enums
still need a known expected enum type or a qualified name.

Methods do not go in the enum body. Declare them in an inherent [impl](methods.md) block.
