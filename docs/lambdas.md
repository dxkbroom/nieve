# Lambdas

Lambdas are first-class function values. A lambda inhabits the `function(...)` type it is passed
into. There is no short `(Int) -> Int` spelling.

## Implicit parameters

`$0`, `$1`, … are zero-indexed bindings of the nearest enclosing lambda. Repeating `$0` names the
same argument. Parameters can be reordered or ignored:

```nieve
function times(_ left: Int, _ right: Int) -> Int { left }

function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
    action(value)
}

function run() -> Int {
    let double: function(_ x: Int) -> Int = { times($0, 2) };
    apply({ times($0, $0) }, 3)
}
```

`$0` in a nested lambda shadows an outer `$0`. Name the outer parameter explicitly to use it:

```nieve
function run() -> Int {
    apply({ outer -> apply({ $0 }, outer) }, 1)
}
```

## Explicit parameters

Write a header before `->`. Mix of explicit names and `$n` in one lambda is an error.

```nieve
{ user -> user.active }
{ accumulator, value -> times(accumulator, value) }
```

Parameter labels follow ordinary parameter style when they are written. Types on the header are
optional; the expected `function(...)` type supplies them.

## Trailing lambdas

A trailing block after a call is the last argument of that call:

```nieve
users.filter { $0.active }
```

means `users.filter({ $0.active })`. This stack allows one trailing lambda. Argument labels on
trailing lambdas, and more than one trailing lambda, are open.

`if ready { 1 }` is still an if-expression. A trailing lambda is not part of an `if` condition.

## Typing

A standalone `{ $0 }` without an expected function type is `nv::semantic::untyped_lambda`. `$n` past
the expected arity is `nv::semantic::lambda_arity`. Captures are lexical.

Left open: return from a non-tail lambda, unused implicit parameters, and inferring a standalone
generic lambda without an annotation.

## Dollar-sign family

This stack introduces the tokens. Only `$n` has lambda meaning here.

- `$n` — implicit lambda parameter
- `$$` — pipeline topic; see [value flow](value_flow.md)
- `$` — partial-application hole; see [callables](callables.md)

Do not reuse `_` as a lambda parameter. String interpolation with `$` is not part of this design.

See [callables](callables.md) for the broader callable model and
[function types](reference/syntax/function.md) for `function(...)` spelling.
