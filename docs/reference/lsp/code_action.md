---
id: nv::lsp::code_action
aliases: [code action, code actions, quickfix, refactor]
title: Code actions in Neovim
description: Apply quick fixes and refactors offered at the cursor.
---

Press `gra` in a Nieve buffer (Neovim's default code-action mapping) or run
`:lua vim.lsp.buf.code_action()` to apply an edit at the cursor. After rebuilding the language
server binary, restart it with `:LspRestart` so new actions show up.

| Kind | When | Action |
| :--- | :--- | :--- |
| Quick fix | A diagnostic with a known repair | Import a missing name, rename a constant, or qualify an ambiguous call |
| Refactor | On a callable that throws | Add the inferred `throws` clause, or omit an explicit one so effects stay inferred |

## Throws annotation

Omitting `throws` still infers the errors that can escape; the language server shows that set as an
inlay after the return type. The refactor switches between that inferred form and a written clause:

```nieve title="inferred throws"
struct Failed {}

function fail() -> Int {
    throw(Failed())
}
```

```nieve title="explicit throws"
struct Failed {}

function fail() -> Int throws Failed {
    throw(Failed())
}
```

See [errors and outcomes](../syntax/errors.md) for `throws`, `Never`, and ceilings.
