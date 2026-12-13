---
id: nv::syntax::errors
aliases: [errors, throw, throws, never, option, result, try, report]
title: Errors and outcomes
description: Raise typed errors with `throw`, and collect them with `try` into `Result`.
---

`throw` is an ordinary call. It has type `Never` and ends the current path. `Never` inhabits every
type in expression position, so `throw(...)` is accepted wherever a value of type `T` is required.

```nieve
struct ParseFailed {
    input: String,
}

function parse_int(_ input: String) -> Int throws ParseFailed {
    throw(ParseFailed(input: input))
}
```

Write `throws` on a declaration to name the errors that may escape. A declared clause is a ceiling:
the body may throw a subset. An error outside the clause is `nv::semantic::escaping_error`. Omitting
`throws` still infers the thrown set; the language server shows that set as an inlay and offers a
[code action](../lsp/code_action.md) to write or omit the clause. Write `throws Never` to require
that no typed error escapes. See [function declarations](function.md#function-types).

Default and constant expressions cannot throw.

## Option, Result, and Report

The prelude defines [enums](enum.md) for optional values and fallible results:

- `Option<T>` is `Some(T)` or `None`.
- `Result<T, E>` is `Ok(T)` or `Err(E)`.
- `Report<E>` wraps a typed error occurrence.

Methods live in inherent [impl](methods.md) blocks. `or_throw` turns `None` or `Err` into a thrown
error; there is no trapping `unwrap` / `expect`. `unwrap_or` and `unwrap_or_else` supply defaults.
`map`, `and_then`, `filter`, `or_else`, `ok_or`, and `flatten` cover common combinators. `Result`
also has `is_ok` / `is_err`, `ok` / `err`, `map_err`, and `or_else`. Payload types that are
`Equatable` / `Hashable` make `Option` and `Result` conform too.

```nieve
function require_name(_ nickname: Option<String>) -> String throws MissingName {
    nickname.or_throw(MissingName())
}

function port_or_throw(_ outcome: Result<Int, InvalidPort>) -> Int throws InvalidPort {
    outcome.or_throw()
}

function doubled(_ value: Option<Int>) -> Option<Int> {
    value.and_then({ n -> .Some(add(n, n)) })
}
```

## try and try_report

`try` runs a callback and captures its errors in `Result<T, E>`. `try_report` uses
`Result<T, Report<E>>`. Their signatures infer the callback's effect, project its errors
into the result type and preserve suspension. Pass a function value, a trailing lambda
or a deferred expression.

```nieve
function collected(_ input: String) -> Result<Int, ParseFailed> {
    try(parse_int(input))
}

function from_block(_ input: String) -> Result<Int, ParseFailed> {
    try { parse_int(input) }
}

function port_or_zero(_ input: String) -> Int {
    try(parse_int(input)).unwrap_or(0)
}
```

See the design note [errors](../../errors.md).
