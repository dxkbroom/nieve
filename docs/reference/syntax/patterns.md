---
id: nv::syntax::patterns
aliases: [pattern, patterns]
title: Patterns
description: Test a value, bind its parts, and destructure structs and enums.
---

A pattern in a [`match`](match.md) arm checks the scrutinee. A bare name binds a new immutable value
in that arm. The wildcard `_` accepts any value without binding it. Integer, string, boolean, and
unit literals match their values. Use `as name` to bind the whole matched value.

```nieve
enum Reading {
    Unavailable,
    Scalar(Int),
    Point { x: Int, y: Int },
}

function horizontal(_ reading: Reading) -> Int {
    match reading {
        .Unavailable -> 0,
        Reading::Scalar(value) -> value,
        .Point(x:, y: 0) -> x,
        .Point(x:, ..) -> x,
    }
}
```

Write unit variants such as `.Unavailable` without parentheses. Use one unlabeled pattern for
a single positional payload. Use field names for struct and record-variant fields. Fields
appear in declaration order. A field can be matched anywhere it can be read. The shorthand
`x:` means `x: x`, and `..` at the end skips the remaining fields.

A qualified constant such as `Limits::CEILING` compares against the scrutinee with the
`nv::op::equals` operation. Constants in another module must be declared `pub const` to be
referenced by path.

Pattern bindings that shadow a visible name produce `nv::semantic::pattern_shadows`.
Use distinct names if a pattern needs several bindings. A `Report` is opaque to patterns.
Bind it as a whole and call `report.error()` to read its error.
