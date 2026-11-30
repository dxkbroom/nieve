---
id: nv::syntax::parameter
aliases: [parameter]
title: Function parameters
description: A parameter has a local binding and can have an external label.
---

| Declaration | At the call site | In the body |
| :--- | :--- | :--- |
| `first: Int` | `first:` | `first` |
| `second input: Int` | `second:` | `input` |
| `_ fallback: Int` | Positional | `fallback` |

## Example

```nieve title="choose.nv"
function choose(first: Int, second input: Int, _ fallback: Int) -> Int {
    input
}
```

See [function declarations](function.md) for the rest of the signature and [function calls](call.md) for how to pass arguments.
