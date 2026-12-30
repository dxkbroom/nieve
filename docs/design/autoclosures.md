# When should an expression become a callback?

Exploring. Can we write a handler as a call inside a larger expression and still see which work
might be skipped or repeated?

## What works today

[try](../mdx/try.mdx) accepts a block, a zero-argument function and a direct expression such as
[try(parse_int(input))](../../examples/syntax/valid/try_result.nv). Its declaration promises
exactly one invocation. [Lowering](../../crates/nieve_analysis/src/semantic/hir_lower.rs) recognizes
specific intrinsics. A user-defined function with the same call count gets no such syntax.

An expression-oriented keyword could compose too. The stronger reason to prefer a declaration
is that a package author should be able to define a comparable operation with ordinary overloads,
documentation and navigation. Try implementing a user-defined recovery function before claiming
the abstraction is general.

## Candidate rule

Sketch only. Following Swift's autoclosure idea, let the caller supply the body of a zero-argument
callback. The callee still calls it explicitly.

```text
fn and(_ left: Bool, #[autoclosure] _ right: fn() -> Bool) -> Bool {
    if left { right() } else { false }
}

and(ready(), send())      → and(ready(), { send() })
try(read())               → try { read() }
repeat(times: 3) { send_request() }
```

Evaluate ordinary arguments in order. Form the callback without running its body. A skipped body
performs no I/O and raises no error. Its possible effects still belong to the callback's type.
A hidden body can run at most once. Require visible callback syntax for repeated work. An explicit
block at an autoclosure parameter must never acquire a second implicit wrapper.

A competing rule keeps blocks mandatory wherever skipping work is surprising. Compare
`cache.unwrap_or(write_and_read())` under both rules. Would a reader know whether the write runs?
Changing eager defaults silently changes programs. A migration can hoist the old default to a
binding to preserve its effects.

## Which methods survive?

Compare the actual [outcome declarations](../../crates/nieve_core_lib/nv/src/outcome.nv).

| Today | Experiment |
| --- | --- |
| Option.unwrap_or and unwrap_or_else | One deferred default. Keep an explicit way to pass a thunk. |
| Option.ok_or and ok_or_else | Same experiment for constructing an error. |
| Option.map_or and map_or_else | Defer the default only. The transform needs a payload. |
| Result.unwrap_or_else and map_or_else | Keep the error-taking callback. A zero-argument thunk loses the error. |
| Result.or_else | Recovery can change the error type. Keep the transform. |

Try two overloads under one name, distinguished by a default expression or an error-taking
closure. Then test `Option<fn() -> Int>`. If `handlers.unwrap_or(make)` can mean either returning
`make` or invoking it, prefer a label or distinct name over guessing. Check partial application
and passing an overloaded method as a value before removing any spelling.

## Pipelines expose the boundary

```text
read() |> try($$)        → let x = read(); try { x }
path |> try(read($$))    → let x = path; try { read(x) }
a |> and($$, check())    → let x = a; and(x, { check() })
check() |> and(a, $$)    → let x = check(); and(a, { x })
f >> g                   → { x -> g(f(x)) }   (unary case)
```

These are evaluation sketches. The first handler cannot catch a failure that produced its input.
Bare stages use first-unlabeled insertion. Bind the input once even with multiple uses of `$$`.
Composition delays the entire chain until invocation. Should we diagnose a handler whose input
has already escaped? Test a throwing input and a counter before choosing.

See [parameter contracts](parameter-contracts.md) for the bound on hidden work and
[short-circuit reasoning](short-circuit.md) for what a skipped argument can prove.

Further reading —
[When can a call hide work?](../inspirations/language.md#when-can-a-call-hide-work)
