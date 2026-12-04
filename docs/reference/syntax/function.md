---
id: nv::syntax::function
aliases: [function]
title: Function declarations
description: Declare a function with a name, typed parameters, a return type, and a body.
---

Write `function`, a name, parameters in parentheses, and `->` followed by the return type. The
body's final expression supplies the result if it has no trailing semicolon. A body with no final
expression has type `Unit`.

Use `pub function` to make the function available for import from other modules in the package.

## Example

```nieve line-numbers title="identity.nv"
function identity(value input: Int) -> Int {
    input
}
```

> [!NOTE]
> Use `()` for a function with no parameters. Here the caller writes `value:` and the function body
> uses `input`.

See [function parameters](parameter.md), [function calls](call.md), [lambdas](lambda.md), and
[local bindings](let.md).

Put type parameters after the function name, as in
`function identity<T>(_ value: T) -> T { value }`. See [generics](generics.md).

## Function types

A type can be a function type. Write the word `function`, a parameter list, `->`, and a return
type. Labels are part of the type; defaults are not. There is no short `(Int) -> Int` form.

```nieve
type Mapper = function(_ id: Int) -> Int;

function apply(_ action: Mapper, _ id: Int) -> Int {
    action(id)
}
```

`throws` on a function type may name a union, and a `type` alias may be a union:

```nieve
type Errors = NetworkError | Timeout;

function parse(_ value: Int) -> Int throws NetworkError | Timeout {
    value
}
```

A declared `throws` clause is a ceiling. The body may throw a subset of the named types. An error
outside the clause is `nv::semantic::escaping_error`. Omitting `throws` still infers the thrown set.
Write `throws Never` to require that no typed error escapes.

`throw(...)` is an ordinary call with type `Never`. See [errors and outcomes](errors.md). A
function name used as a value, `$` holes, and `>>` are [composition](composition.md).

## Contracts

A calls-in-place contract identifies a callback parameter by its binding name and promises
that the callable invokes it synchronously without letting it escape. Use `.ExactlyOnce`,
`.AtMostOnce`, `.AtLeastOnce`, or `.Unknown` to state the count on normal completion.

```nieve
#[contract::calls_in_place(action, count: .AtMostOnce)]
function when_ready(_ ready: Bool, _ action: function() -> Unit) -> Unit {
    if ready { action(); };
}
```

The checker reports `nv::contract::invocation_count` when a normal path violates the count
and `nv::contract::escaping_callback` when the callback can escape. The same attribute can
appear before a function type. A value used for that type must provide the promised guarantee,
so an exactly-once callable can satisfy a type that requires at most one invocation.

An implication describes a type guarantee on a normal return or on a particular boolean result.
Write `when: returned_normally()`, `when: returned(true)`, or `when: returned(false)`.
The condition names a parameter in the form `condition: is<T>(parameter)`. The checker reports
`nv::contract::unverified` when it cannot prove the declared guarantee.

## Early returns

`return value` exits the enclosing function or initializer. The value must fit its result
type. In a function that returns `Unit`, write `return` to return `()`.

A `return` expression has type `Never`, so it can appear in a `match` arm or in the `else`
block of a destructuring binding.
