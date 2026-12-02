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

Put explicit type arguments in angle brackets, as in `identity<Int>(1)`. See [generics](generics.md).
