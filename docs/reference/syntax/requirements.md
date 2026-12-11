---
id: nv::syntax::requirements
aliases: [requirement, requires, requirements]
title: Requirements
description: Declare named contextual requirements and write `requires` clauses on callables.
---

A requirement names a contextual dependency by declaration identity. Its type is the value looked up
at use sites. Two requirements stay distinct even when they share a type.

```nieve
pub requirement logger: Int;
requirement replica: Int;
```

`requirement` is only special at the start of an item, so an ordinary parameter or binding may still
be named `requirement`.

## Requires clauses

Write `requires` after the effect clause on a function, method, trait method, or initializer. Each
entry may carry pending effects in parentheses.

```nieve
function load() -> Int requires logger {
    1
}

function start() -> Int
effects suspend
requires logger, task_scope(suspend throws Int) {
    1
}
```

Inference, `provide`, and the rest of the checker for requirements land in later releases. A written
clause is already part of the parse tree and AST.
