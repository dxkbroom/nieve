---
id: nv::syntax::struct
aliases: [struct]
title: Struct declarations
description: Define fields, field defaults, and initializers.
---

A struct declares a named type with stored fields. A bare field and a `let` field are immutable
after construction. A `var` field can be assigned through a writable place, such as a local
`var`, a [writable parameter](mutation.md), or `var self`.
Use a dot to read a field.

```nieve
struct RetryPolicy {
    let max_attempts: Int = 3,
    var delay_ms: Int = 250,
}

function resume_delay() -> Int {
    var policy = RetryPolicy(max_attempts: 5);
    policy.delay_ms = add(policy.delay_ms, 200);
    policy.delay_ms
}
```

The bundled memberwise initializer template supplies a constructor for a struct that
declares no initializer. Field names label the arguments and field defaults supply omitted
values. Find the declaration behind a constructor's argument label at the corresponding
field.

Named construction uses labeled arguments, the same form [enums](enum.md) use for named-field
variants: `RetryPolicy(max_attempts: 5)` and `Event::Moved(x: 0, y: 0)`.

When a struct has no custom initializers, call its name with one labeled argument for each required
field. A field with a default can be omitted or overridden. Field defaults use the declaration scope
and are evaluated in field order after the supplied arguments.

## Type parameters

Declare type parameters after a struct's name. Field types can refer to those parameters, and
named construction infers the type arguments from the supplied field values.

```nieve
struct Pair<T> {
    first: T,
    second: T,
}

function offsets() -> Pair<Int> {
    Pair(first: 0, second: 64)
}
```

## Custom initialization

Declare one or more `init` overloads to define how callers construct the type. Callers use the
struct name and the initializer's argument labels. Declaring an `init` removes the generated
memberwise initializer. Inside an initializer, `Self { ... }` builds a complete value, supplying
every field that lacks a default. `Self(...)` delegates to another initializer on the same type.

```nieve
struct UploadChunk {
    offset: Int,
    length: Int,
    var attempts_made: Int = 0,

    init(offset: Int, length: Int) {
        Self { offset: offset, length: length }
    }

    init(start: Int, end_exclusive: Int) {
        Self(offset: start, length: subtract(end_exclusive, start))
    }
}
```

Within a package, declare `pub struct` and import it with `types:` to use it from another module.
Custom initializers intended for callers in other modules also use `pub`.

## Field visibility

A field is private to its declaring file unless it is marked `pub`. Same-file code can read and
write private fields and mention them in memberwise construction and patterns. Another file that
names a private field gets `nv::semantic::private_member`. There is no package-only tier: choose
`pub` or keep the field file-private.

```nieve
pub struct Cell {
    pub value: Int,
    sealed: Int = 0,
}
```

`Cell(value: 3)` from another file is fine when `sealed` has a default. Reading `cell.sealed` from
another file is not. Derive templates and memberwise construction only see fields the call site is
allowed to name.

Methods do not go in the struct body. Declare them in an inherent [impl](methods.md) block.
