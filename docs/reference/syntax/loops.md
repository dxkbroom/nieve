---
id: nv::syntax::loops
aliases: [loop, loops, while]
title: Loops and jumps
description: Repeat a block with while and direct control with break and continue.
---

A `while` statement repeats its block while the condition is true. The condition has type
`Bool`. A loop ends at the closing brace and takes no semicolon.

```nieve
function countdown(_ start: Int) -> Int {
    var remaining = start;
    var steps = 0;
    while less_than(0, remaining) {
        remaining = subtract(remaining, 1);
        steps = add(steps, 1);
    }
    steps
}
```

Use `while let pattern = value { ... }` to repeat while the value matches a
[pattern](patterns.md). The pattern bindings are scoped to the loop body.

Use `break` to leave the nearest loop or `continue` to begin its next iteration. To target an
enclosing loop, give it a label such as `outer: while ready { ... }` and write `break outer`
or `continue outer`. An enclosing loop label must be unique. Both jumps have type `Never`,
so they can appear wherever an expression is expected, including an arm of a `match`.

Use `while true { ... }` for a loop that ends through a jump.
