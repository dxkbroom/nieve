---
id: nv::syntax::parameter
aliases: [parameter]
title: Function parameters
description: A parameter has a local binding and can have an external label.
---

| Declaration | At the call site | In the body | Mode |
| :--- | :--- | :--- | :--- |
| `first: Int` | `first: value` | `first` | Value |
| `second input: Int` | `second: value` | `input` | Value |
| `_ fallback: Int` | `value` | `fallback` | Value |
| `to var amount: Int` | `to: &place` | `amount` | Writable |
| `_ var amount: Int` | `&place` | `amount` | Writable |

Use `var amount: Int` when the label and binding have the same name.
[Writable parameters](mutation.md) require `&` and cannot take a default.

## Example

```nieve title="choose.nv"
function choose(first: Int, second input: Int, _ fallback: Int) -> Int {
    input
}
```

## Default values

Put `= expression` after the parameter type to make an argument optional. A default is checked where
it is declared and can refer to earlier parameters. At a call, supplied arguments are evaluated in
source order, then omitted defaults are evaluated in parameter order. Only supplied arguments and
explicit type arguments participate in generic inference.

```nieve
function retry_delay(
    _ deadline_ms: Int,
    delay_ms: Int = divide(deadline_ms, 10),
    ceiling_ms: Int = 1000
) -> Int {
    if less_than(ceiling_ms, delay_ms) { ceiling_ms } else { delay_ms }
}

function resume_delay(_ deadline_ms: Int) -> Int {
    retry_delay(deadline_ms, ceiling_ms: 5000)
}
```

A later labeled argument can skip earlier defaults. Positional arguments fill the next slot when
that slot is positional. Defaults cannot throw. When more than one overload matches the supplied
arguments and can fill its remaining parameters with defaults, the call is ambiguous.

See [function declarations](function.md) for the rest of the signature and [function calls](call.md)
for how to pass arguments.

Use [`label: default`](call.md#select-a-default-explicitly) to supply a label while retaining the
declaration's default. The default is evaluated in parameter order along with other defaults, and it
does not supply a type argument for generic inference.

The same labels appear on a [function type](function.md#function-types). Defaults do not.
