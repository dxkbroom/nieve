---
id: nv::syntax::function
aliases: [function]
title: Function declarations
description: Declare a function with a name, typed parameters, a return type, and a body.
---

Write `function`, a name, parameters in parentheses, and `->` followed by the return type. The body's final expression supplies the result if it has no trailing semicolon. A body with no final expression has type `Unit`.

Use `pub function` to make the function available for import from other modules in the package.

## Example

```nieve line-numbers title="identity.nv"
function identity(value input: Int) -> Int {
    input
}
```

> [!NOTE]
> Use `()` for a function with no parameters. Here the caller writes `value:` and the function body uses `input`.

See [function parameters](parameter.md), [function calls](call.md), and [local bindings](let.md).

Put type parameters before the function name, as in `function <T> identity(_ value: T) -> T { value }`. See [generics](generics.md).
