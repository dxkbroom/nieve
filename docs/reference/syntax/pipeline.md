---
id: nv::syntax::pipeline
aliases: [pipeline, pipelines, pipe]
title: Pipelines
description: Thread a value through stages with `|>`, `$$`, and first-unlabeled insertion.
---

A pipeline evaluates its left-hand value once and passes it to each stage. Stages are calls, bare
callables, field or method forms on `$$`, or other expressions that mention `$$`.

When a stage does not mention `$$`, the input is inserted as the first argument, and only if that
parameter has no external label.

```nieve
#![scope::import(nv::op, members: [concat, get])]

fn join(_ left: String, _ right: String) -> String {
    left |> concat(right)
}

fn first(_ values: Vec<Int>) -> Option<Int> {
    values |> get(at: 0)
}
```

`$$` is the stage input. Using it disables insertion. `load_user() |> compare($$, $$)` evaluates
`load_user()` once.

```nieve
fn trim(_ value: String) -> String { value }
fn lowercase(_ value: String) -> String { value }

fn clean(_ text: String) -> String {
    text |> trim |> lowercase
}

fn titled(_ user: User) -> String {
    user |> $$.display_name()
}
```

A lambda with one parameter can also be a bare stage. The input supplies its parameter type.

```nieve
fn increment(_ number: Int) -> Int {
    number |> { value -> add(value, 1) }
}
```

A lambda in a stage does not capture the outer topic. Nested pipelines bind their own `$$`.
`users |> filter { $0.active }` looks up `filter` lexically. `users |> $$.filter { $0.active }` is
the method form. Pipelines do not look up methods on their own.

`>>` composes callables and is not a pipeline operator; see
[partial application and composition](composition.md).

See the design note [value flow](../../value_flow.md). Methods remain available without a pipeline;
see [inherent methods](methods.md).

A pipeline passes values. A [writable-place parameter](mutation.md) uses a direct call with `&`.
