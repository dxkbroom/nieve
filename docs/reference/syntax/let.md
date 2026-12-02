---
id: nv::syntax::let
aliases: [let]
title: Local bindings
description: Give a value a local name with let.
---

Write `let name = expression;` to introduce a local binding. Nieve infers the type from the initializer. An explicit annotation, as in `let name: Int = expression;`, checks the initializer against that type.

## Example

```nieve
function nested(_ input: Int) -> Int {
    let result = {
        let input = input;
        input
    };
    result
}
```

A binding is visible after its semicolon through the end of the block, including in nested blocks. A nested binding can shadow an outer binding or parameter. Its initializer still sees the outer name. Declaring the same name twice in one block is an error.

An expression followed by a semicolon discards its result. The final expression without a semicolon supplies the block's value. A block without a final expression has type `Unit`.
