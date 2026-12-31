---
id: nv::syntax::deferred
aliases: [deferred, lazy]
title: Deferred evaluation
description: Tell which work runs inside a handler and which arguments evaluate immediately.
---

`try(read())` evaluates the call inside the handler. The explicit block `try { read() }`
shows the same boundary. You can also pass a zero-argument function as `try(read)`.

```nieve
fn read() -> String throws String { throw("missing") }

fn message() -> String throws Never {
    try(read()).unwrap_or("fallback")
}
```

Moving `read()` into an earlier binding lets the error escape before `try` runs. A
[pipeline](pipeline.md) also evaluates its input first.

Ordinary arguments evaluate eagerly. A [calls-in-place contract](contract.md) alone does
not wrap an expression in a callback. For lazy fallback on an `Option`, pass a function to
`unwrap_or_else`. For cleanup at block exit, see [defer](defer.md).
