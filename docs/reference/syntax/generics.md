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

function example() -> List<Int> {
    let inferred = keep([1, 2]);
    keep<List<Int>>(inferred)
}
```

Built-in applied types include `List<T>`, `Set<T>`, `Map<K, V>`, `IndexMap<K, V>`, `Entry<K, V>`,
`Option<T>`, and `Result<T, E>`. Type arguments can be nested. See
[errors and outcomes](errors.md) for `Option`, `Result`, and `Report`.

```nieve
function empty_by_zone() -> Map<String, List<Int>> {
    [:]
}
```

Repeated uses of a type parameter must agree. Supply an explicit type argument when the call
provides too little evidence. For example, `keep<List<Int>>([])` gives the empty initializer its
element type.

See [collection initializers](collection.md) for contextual typing of brackets.

Write `type Name = Type` to name a type. The right-hand side may be a union or a
[function type](function.md#function-types).

```nieve
type Errors = NetworkError | Timeout;
type Mapper = function(_ id: Int) -> Int throws Errors;
```
