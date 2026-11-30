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
| Function name at a declaration or call | Function signature |
| Parameter binding or use in the body | Parameter declaration with its label and type |
| Argument label in a call | Declaration of the corresponding parameter |

## Example

```nieve title="hover targets"
function identity(value input: Int) -> Int {
    input
}

function main() -> Int {
    identity(value: 42)
}
```

Run `nieve docs function` for the full [function declaration reference](../syntax/function.md).
