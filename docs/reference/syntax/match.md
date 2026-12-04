---
id: nv::syntax::match
aliases: [match]
title: Match expressions
description: Branch on values with patterns, guarded arms, and exhaustiveness checks.
---

A `match` evaluates its scrutinee and tests the arms in source order. Each arm has a
[pattern](patterns.md) and a result expression, separated by `->`. Arms are separated by
commas and can end with a trailing comma. A block is also a result expression.

```nieve
function port_label(_ port: Option<Int>, _ default_port: Int) -> String {
    match port {
        .Some(value) if nv::op::equals(value, default_port) -> "default",
        .Some(80) -> "http",
        .Some(value) -> {
            let fallback = "custom";
            fallback
        },
        .None -> "unset",
    }
}
```

A guard follows the pattern and must have type `Bool`. The arm's bindings are in scope in
both the guard and the result expression.

Every possible scrutinee value must be covered by an unguarded arm. For example, a `Bool`
can be covered by `true` and `false`. The checker reports `nv::semantic::non_exhaustive_match`
with missing patterns, and `nv::semantic::unreachable_pattern` when earlier unguarded arms
already cover an arm.

The result expressions have a common type. An arm that exits with `Never` does not constrain
the result type. Write a semicolon after the closing brace to use a `match` as a statement.

As with an `if` condition, the scrutinee cannot end in a trailing lambda. Use an ordinary
parenthesized call or bind the call result before matching it.

A struct pattern can select a member of a union. An enum member is covered when all its variants
are covered. In a union, a leading-dot name refers to a variant if exactly one enum member
provides it. When several members provide the name, qualify it with the enum type.
