---
title: Iterate, skip items, and exit early
description: Use for, while, and loop labels to choose how work repeats.
---

A `for` loop reads one item at a time. Use a pattern in its header to bind each item. When an
item needs a conditional pattern, bind the whole item in the header and match inside the loop.

```nieve
function first_positive(_ readings: Vec<Option<Int>>) -> Option<Int> {
    scan: for reading in readings {
        let .Some(value) = reading else {
            continue scan;
        };
        if less_than(0, value) {
            return .Some(value);
        };
    }
    .None
}
```

Here `continue scan` skips missing readings. A `break scan` would leave the loop and resume
at `.None`. A `return` leaves the entire function. Labels let a jump target an enclosing loop
when loops are nested.

Use `while` to repeat a block while a Boolean condition holds.

```nieve
function steps_to_zero(_ start: Int) -> Int {
    var remaining = start;
    var steps = 0;
    while less_than(0, remaining) {
        remaining = subtract(remaining, 1);
        steps = add(steps, 1);
    }
    steps
}
```

A `while let` loop repeats while its condition matches a pattern. A `for` loop can read from
a collection or a host iterator and inherits the iterator's effects. Use
[`defer`](/docs/syntax/defer) inside a loop body for cleanup on each iteration's exit.

See the [loop reference](/docs/syntax/loops) and [traits and effects](/docs/syntax/traits).
