---
id: nv::syntax::lambda
aliases: [lambda, lambdas, trailing-lambda]
title: Lambdas
description: Write function values with `$n`, explicit `{ a, b -> }` headers, and trailing blocks.
---

A lambda is a function value. It takes the `function(...)` type expected at that position.

## Implicit parameters

```nieve
function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
    action(value)
}

function run() -> Int {
    apply({ $0 }, 1)
}
```

`$0` is the first parameter of the nearest lambda. `$1` is the second. The same `$n` may appear more
than once.

## Explicit parameters

```nieve
{ a, b -> a }
```

Do not mix an explicit header with `$n` in the same lambda.

## Trailing lambda

```nieve
users.filter { $0.active }
```

is `users.filter({ $0.active })`. One trailing lambda fills the last written argument. `if`
conditions still use `{` for the then-block.

A lambda used where no `function(...)` type is expected is an error.

`$` without a digit is a partial-application hole, not a lambda parameter. See
[partial application and composition](composition.md).

See the design note [lambdas](../../lambdas.md).
