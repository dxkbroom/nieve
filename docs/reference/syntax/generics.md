---
id: nv::syntax::generics
aliases: [generics, type_arguments]
title: Generics
description: Declare type parameters and apply generic types and functions with angle brackets.
---

Put function type parameters after the name. At a call, put explicit type arguments after the name
or let the checker infer them from the arguments.

```nieve
function keep<T>(_ value: T) -> T {
    value
}

function example() -> Vec<Int> {
    let inferred = keep([1, 2]);
    keep<Vec<Int>>(inferred)
}
```

The bundled package provides types including `Vec<T>`, `IndexSet<T>`, `IndexMap<K, V>`,
`Entry<K, V>`, `Option<T>`, and `Result<T, E>`. Type arguments can be nested. See
[errors and outcomes](errors.md) for `Option`, `Result`, and `Report`.

```nieve
function empty_by_zone() -> IndexMap<String, Vec<Int>> {
    [:]
}
```

Repeated uses of a type parameter must agree. Supply an explicit type argument when the call
provides too little evidence. For example, `keep<Vec<Int>>([])` gives the empty initializer its
element type.

See [collection initializers](collection.md) for contextual typing of brackets.

Write `type Name = Type` to name a type. The right-hand side may be a union or a
[function type](function.md#function-types).

```nieve
type Errors = NetworkError | Timeout;
type Mapper = function(_ id: Int) -> Int throws Errors;
```

## Runtime type tests

`is<T>(value)` tests whether a value has the runtime type `T`. Non-generic structs and enums,
and primitives without type arguments can be tested. A test such as `is<Vec<Int>>(value)`
produces `nv::semantic::type_test_unsupported`.

```nieve
function number_or_zero(_ value: Int | String) -> Int {
    if is<Int>(value) { value } else { 0 }
}
```

In the true branch the value has the tested type. In the false branch the tested type is
removed from a union. `not` reverses the branches. A branch that exits with `Never`
leaves the surviving branch's narrowing available afterwards.

Narrowing applies to parameters, local bindings, and read-only fields reached through them.
Assigning a `var` invalidates its narrowing. A lambda that can escape does not keep the
narrowing of captured `var` bindings.

A verified `#[contract::implies]` can narrow an argument when a user predicate succeeds.
An implication about `.Returned(true)` only provides information in the true branch.

Use `when` to constrain type parameters with [traits](traits.md#generic-bounds).
