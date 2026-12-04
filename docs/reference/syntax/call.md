---
id: nv::syntax::call
aliases: [call]
title: Function calls
description: Pass labeled or positional arguments in parameter order.
---

Use the function name followed by arguments in parentheses.

## Example

```nieve title="nested call"
choose(first: 1, second: identity(value: 42), 0)
```

- Write `label: expression` for a labeled argument.
- Write the expression by itself for a positional argument.
- Use `()` for a call with no arguments.

See [function parameters](parameter.md) for the three parameter forms.

Put explicit type arguments in angle brackets, as in `identity<Int>(1)`. See
[generics](generics.md).

## Select a default explicitly

Write `label: default` to use the selected callable's declared default. The label must belong to a
parameter with a default. This lets you distinguish overloads without copying the current default
expression.

```nieve
function choose(width: Int, height: Int = 600) -> Int {
    height
}

function choose(width: Int, dpi: Int = 300) -> Int {
    dpi
}

function print_density() -> Int {
    choose(width: 800, dpi: default)
}
```

`choose(width: 800)` is ambiguous. The editor can offer **Use the default height** and
**Use the default dpi**. Each inserts a distinguishing labeled argument. See
[function parameters](parameter.md#default-values) for evaluation order.

## Methods, trailing lambdas, and holes

Write `value.method(args)` for an inherent method. See [inherent methods](methods.md).

A single trailing lambda fills the last written argument, as in `users.filter { $0.active }`. See
[lambdas](lambda.md).

`$` in an argument specializes the call instead of invoking it. `>>` composes callables. See
[partial application and composition](composition.md).
