---
id: nv::lsp::hover
aliases: [hover]
title: Hover in Neovim
description: Inspect Nieve syntax and declarations at the cursor.
---

Press `K` in a Nieve buffer or run `:NieveHover` to show a reference or signature.

| Cursor target | Hover content |
| :--- | :--- |
| `function` keyword | Declaration syntax and an example |
| `enum`, `impl`, `throws`, or `type` | Matching syntax reference page |
| Function name at a declaration or call | Function signature |
| Function value, `$` hole, or `>>` binding | Derived `function(...)` type |
| Parameter binding or use in the body | Parameter declaration with its label and type |
| Argument label in a call | Declaration of the corresponding parameter |
| Method or associated function | Method signature |
| Enum type or variant | Enum or variant declaration |
| Type alias name at a declaration or use | `type Name = …` signature |
| `\(` of an interpolation hole | The chosen `interpolate` overload |
| A label inside a hole | Declaration of the matching overload parameter |
| Built-in type name | Type signature, description, and the `nv::` path it resolved to |
| Struct that shadows a prelude type | Struct declaration and the prelude type it shadows |

## Example

```nieve title="hover targets"
function identity(value input: Int) -> Int {
    input
}

function main() -> Int {
    identity(value: 42)
}
```

Run `:NieveDocs function` in Neovim or `nieve docs function` in the terminal for the full
[function declaration reference](../syntax/function.md). Use `:NieveDocs` to pick a topic.
