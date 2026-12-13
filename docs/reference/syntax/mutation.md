---
id: nv::syntax::mutation
aliases: [mutation, writable-place, var-self]
title: Mutation
description: Update writable places through assignments, receivers, and arguments.
---

A writable place is a `var` local, a `var` parameter, `var self`, or a `var` field reached
through another writable place. A `let` field stays read-only, even on a writable receiver.

## Writable receivers

Use `var self` to write fields of a receiver or call another writable method on it.

```nieve
struct Counter {
    var count: Int = 0,
}

impl Counter {
    function increment(var self) -> Unit {
        self.count = add(self.count, 1);
    }
}

function twice() -> Int {
    var counter = Counter();
    counter.increment();
    Counter::increment(&counter);
    counter.count
}
```

Calling a writable method on a read-only receiver raises `nv::semantic::immutable_receiver`.
The editor can offer to change a local receiver declaration from `let` to `var`.

## Compound updates

There is no `+=` syntax. Use named methods on a writable place instead: `add_assign`,
`subtract_assign`, and `multiply_assign` on numeric types, `toggle` on `Bool`, and
`concat_assign` on `StringBuilder` (same as `append`).

```nieve
function bump(_ start: Int) -> Int {
    var total = start;
    total.add_assign(1);
    total
}

function flip(_ start: Bool) -> Bool {
    var flag = start;
    flag.toggle();
    flag
}
```

## Writable parameters

Write `var` before the binding in a [parameter](parameter.md) declaration, and pass the place
with `&` at the call site. A write through the parameter updates the caller's place.

```nieve
function shift(by var amount: Int, _ step: Int) -> Unit {
    amount = add(amount, step);
}

function offset() -> Int {
    var position = 3;
    shift(by: &position, 2);
    let by_one: function(by var amount: Int) -> Unit = shift(by: &$, 1);
    by_one(by: &position);
    position
}
```

The writable mode is part of a function type. A writable slot in a partial application takes
`&$`. A [pipeline](pipeline.md) can fill value slots.

Within a call, a writable argument must be exclusive. Two distinct fields of the same struct
can be writable arguments, but a whole struct overlaps all its fields. Borrowing a place with
`&` ends any type narrowing of that place. A lambda can capture a writable parameter when the
parameter receiving that lambda is guaranteed to call it in place.

Assignments and ordinary arguments copy values. A writable argument grants access to a place
for the duration of that call.

Collection storage has value semantics. Copying storage can share its backing data until a write
needs a separate copy.
