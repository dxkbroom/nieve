---
title: Match an event and use its payload
description: Destructure enum values, use guards, and handle every variant.
---

Use `match` when the result depends on several shapes of a value. Each arm establishes which
variant arrived and can bind its payload by name.

```nieve
enum JobState {
    Queued,
    Failed(String),
    Retrying { attempt: Int, delay: Int },
}

function next_delay(_ state: JobState) -> Int {
    match state {
        .Queued -> 0,
        .Failed(_) -> 0,
        .Retrying(attempt: 1, delay:) -> delay,
        .Retrying(delay:, ..) -> add(delay, delay),
    }
}
```

The first retry arm matches exactly attempt `1`. The next retry arm covers the other attempts.
`delay:` binds the field to a local named `delay`. The `..` skips remaining fields, and `_`
ignores a positional payload. Each arm produces an `Int`.

A guard can test a fact that the shape alone cannot describe. Keep an unguarded arm to handle
the same constructor when the guard fails.

```nieve
function label(_ delay: Option<Int>) -> String {
    match delay {
        .Some(value) if less_than(0, value) -> "waiting",
        .Some(_) -> "due",
        .None -> "unscheduled",
    }
}
```

Use [`let ... else`](/docs/syntax/let) when you need one shape and can leave early on the other
cases. The [pattern reference](/docs/syntax/patterns) covers named fields, alternatives in a union,
and whole-value bindings with `as`.
