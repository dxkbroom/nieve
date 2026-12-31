---
id: nv::syntax::errors
aliases: [errors, throw, throws, never, report]
title: Errors and outcomes
description: Raise typed errors with `throw`, and collect them with `try` into `Result`.
---

`throw` is an ordinary call. It has type `Never` and ends the current path. `Never` inhabits every
type in expression position, so `throw(...)` is accepted wherever a value of type `T` is required.

```nieve
struct ParseFailed {
    input: String,
}

fn parse_int(_ input: String) -> Int throws ParseFailed {
    throw(ParseFailed(input: input))
}
```

Write `throws` on a declaration to name the errors that may escape. A declared clause is a ceiling:
the body may throw a subset. An error outside the clause is `nv::semantic::escaping_error`. Omitting
`throws` still infers the thrown set; the language server shows that set as an inlay and offers a
[code action](../../../../cli/docs/reference/lsp/code_action.md) to write or omit the clause. Write `throws Never` to require
that no typed error escapes. See [function declarations](function.md#function-types).

Default and constant expressions cannot throw.

## Option, Result, and Report

The prelude defines [enums](enum.md) for optional values and fallible results:

- `Option<T>` is `Some(T)` or `None`.
- `Result<T, E>` is `Ok(T)` or `Err(E)`.
- `Report<E>` wraps a typed error occurrence.

Use `or_throw` to turn an absent value or a failed result into a thrown error. Use
`unwrap_or` for an eager default or `unwrap_or_else` for a callback.

## try and try_report

`try` runs an action and captures typed errors in `Result<T, E>`. `try_report` keeps the error in
a `Report<E>`. Both preserve other effects such as suspension. See
[deferred evaluation](deferred.md) for the boundary around a throwing call.
