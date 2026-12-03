---
id: nv::syntax::composition
aliases: [composition, partial, hole, holes]
title: Partial application and composition
description: Specialize a call with `$` holes, or compose callables with `>>`.
---

A function name without `()` is a function value. Overload choice uses the expected
`function(...)` type. See [function types](function.md#function-types). A call still means a
call: `multiply(2)` is not implicit partial application.

## Partial application

`$` is a hole in argument position. A call that contains one or more holes specializes the callee
instead of invoking it. Each `$` is a distinct remaining parameter. `multiply($, $)` is binary.
Reusing one remaining parameter is a [lambda](lambda.md): `{ multiply($0, $0) }`.

Remaining parameters keep their external labels, order, types, unbound defaults, and thrown errors.

```nieve
function multiply(_ x: Int, _ y: Int) -> Int {
    x
}

function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
    action(value)
}

function run() -> Int {
    let double: function(_ x: Int) -> Int = multiply($, 2);
    apply(double, 3)
}
```

A labeled remaining parameter is still labeled at the later call. Writing `$` on a defaulted
parameter preserves that default. Bound arguments are evaluated when the specialized callable is
built, not on each later call.

A bare `$` outside a call argument is `nv::semantic::partial_hole`.

## Composition

`>>` takes callable values and produces a callable. It does not insert arguments the way
[pipelines](pipeline.md) do with `|>`. The composed callable keeps the first stage's input
signature, labels included, and the last stage's return type. Each later stage must accept the
previous result as a single unlabeled argument. A labeled later parameter needs an adapter, usually
a lambda.

```nieve
function plus(_ x: Int, _ y: Int) -> Int {
    x
}

function as_text(_ value: Int) -> String {
    "1"
}

function trim(_ value: String) -> String {
    value
}

function greet(to name: String) -> String {
    name
}

function numbers() -> function(_ x: Int, _ y: Int) -> String {
    plus >> as_text
}

function named() -> function(_ value: String) -> String {
    trim >> { value -> greet(to: value) }
}
```

`>>` uses the same chaining layer as `|>`: left-associative, written as a chain of stages. The two
operators do not mix in one chain. Group with a block if a pipeline result must be composed, or a
composed callable must be used as a pipeline stage.

Thrown errors from the stages combine as ordinary `throws` unions. A later stage that cannot accept
the previous result is `nv::semantic::composition_stage`.

Hover on the specialized or composed binding shows the derived `function(...)` type. Navigation
from the callee name still reaches the original declaration.

See the design note [callables](../../callables.md).
