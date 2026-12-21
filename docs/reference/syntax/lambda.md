---
id: nv::syntax::lambda
aliases: [lambda, lambdas, trailing-lambda]
title: Lambdas
description: Write function values with `$n`, explicit `{ a, b -> }` headers, and trailing blocks.
---

A lambda is a function value. It takes the `fn(...)` type expected at that position.

## Implicit parameters

```nieve
fn apply(_ action: fn(_ value: Int) -> Int, _ value: Int) -> Int {
    action(value)
}

fn run() -> Int {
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

A lambda used where no `fn(...)` type is expected is an error, except as a bare
[pipeline stage](pipeline.md).

## Captures

Lambdas can capture immutable bindings and parameters from enclosing scopes by value.
A returned lambda retains its captured values.

```nieve
fn offset(_ amount: Int) -> fn(_ value: Int) -> Int {
    { value -> add(value, amount) }
}
```

Executing lambdas that capture mutable bindings or writable-place parameters is currently
unsupported.

`$` without a digit is a partial-application hole, not a lambda parameter. See
[partial application and composition](composition.md).

See the design note [lambdas](../../lambdas.md).

## Exiting a lambda

`give value` exits the nearest lambda with that value. Write `give` to produce `()`.
Both forms have type `Never`. A `give` outside a lambda produces
`nv::semantic::give_outside_lambda`.

```nieve
fn non_negative(_ input: Option<Int>) -> Option<Int> {
    input.map({ value ->
        if less_than(value, 0) { give 0; };
        value
    })
}
```

A `return`, `break`, or `continue` can cross a lambda boundary when the lambda was
passed directly to a parameter with a verified
[calls-in-place contract](function.md#contracts). Each enclosing lambda crossed by the
jump needs this guarantee. Other cross-boundary jumps produce
`nv::semantic::jump_out_of_lambda`.
