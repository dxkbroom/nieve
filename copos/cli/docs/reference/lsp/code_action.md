---
id: cli::lsp::code_action
aliases: [nv::lsp::code_action, code action, code actions, quickfix, refactor]
title: Code actions in Neovim
description: Apply quick fixes and refactors offered at the cursor.
---

Press `gra` in a Nieve buffer (Neovim's default code-action mapping) or run
`:lua vim.lsp.buf.code_action()` to apply an edit at the cursor. After rebuilding the language
server binary, restart it with `:LspRestart` so new actions show up.

| Kind | When | Action |
| :--- | :--- | :--- |
| Quick fix | A diagnostic with a known repair | Import a missing name, rename a constant, or qualify an ambiguous call |
| Quick fix | `redundant_interpolation` | Replace `"\(s)"` with `s` |
| Quick fix | `not_interpolatable` | Wrap the value in `debug(...)` |
| Refactor | On a callable that throws | Add the inferred `throws` clause, or omit an explicit one so effects stay inferred |
| Refactor | On a `let` binding | Add the inferred type annotation, or omit an explicit `: Type` so the type stays inferred |

## Throws annotation

Omitting `throws` still infers the errors that can escape; the language server shows that set as an
inlay after the return type. The refactor switches between that inferred form and a written clause:

```nieve title="inferred throws"
struct Failed {}

fn fail() -> Int {
    throw(Failed())
}
```

```nieve title="explicit throws"
struct Failed {}

fn fail() -> Int throws Failed {
    throw(Failed())
}
```

See [errors and outcomes](../../../../nv/docs/reference/syntax/errors.md) for `throws`, `Never`, and ceilings.

## Let type annotation

Omitting `: Type` on a `let` still infers the binding's type when the initializer provides one; the
language server shows that type as an inlay after the name. The refactor switches between that
inferred form and a written annotation:

```nieve title="inferred let type"
fn sample() -> Int {
    let count = 1;
    count
}
```

```nieve title="explicit let type"
fn sample() -> Int {
    let count: Int = 1;
    count
}
```

Some initializers, such as untyped lambdas, still need a written annotation to type-check. See
[local bindings](../../../../nv/docs/reference/syntax/let.md).
