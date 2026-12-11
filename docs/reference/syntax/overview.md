---
id: nv::syntax::overview
aliases: [syntax, overview]
title: Supported syntax
description: See what the Nieve parser and checker accept today.
---

Use `nieve tree` to inspect concrete syntax and `nieve check` to check files or packages.

- [Operations](operations.md) covers shared verbs, contributions from other packages, and provider
  selection.
- [Requirements](requirements.md) covers `requirement` declarations and `requires` clauses.
- [Declaration documentation](documentation.md) covers attaching Markdown for hover.
- [Function declarations](function.md), [parameters](parameter.md), and [calls](call.md) cover
  labels, defaults, result types, effect declarations, and `function(...)` types. A `type` alias may
  name a union or a function type.
- [Errors and outcomes](errors.md) covers `throw`, `Never`, `try`, `try_report`, `Option`,
  `Result`, and `Report`.
- [Generics](generics.md) covers angle-bracket type parameters and arguments.
- [Traits and effects](traits.md) covers trait bounds, associated items, and suspension.
- [Mutation](mutation.md) covers writable receivers and arguments.
- [Local bindings](let.md) covers `let`, `var`, and `const`.
- [Structs](struct.md) covers fields, initializers, `Self` construction, and field access.
- [Matching](match.md) branches on values and their parts. [Patterns](patterns.md) covers
  bindings and destructuring in an arm.
- [Loops](loops.md) covers `while`, `while let`, `for`, and looping jumps.
- [Deferred cleanup](defer.md) covers cleanup at block exits.
- [Enums](enum.md) covers variants, qualified construction, and the leading-dot shorthand.
- [Inherent methods](methods.md) covers `impl Type { ... }`, `self`, `value.method()`, and
  `Type::method(value)`. UFCS was considered and rejected.
- [Lambdas](lambda.md) covers `$n`, `{ a, b -> ... }`, and a single trailing lambda as the last
  argument of a call.
- [Pipelines](pipeline.md) covers `|>`, `$$`, first-unlabeled insertion, and bare callable stages.
  Pipelines are complementary to methods, not mandatory.
- [Partial application and composition](composition.md) covers `$` holes and `>>`.
- [Numbers](numeric.md), [strings](string.md), and [collections](collection.md) cover the
  corresponding literal and initializer forms. Boolean literals are `true` and `false`.
- [Comments](comment.md) begin with `//`.

Blocks use braces. A final expression supplies the result. The literal `()` is the value of
type `Unit`. A block without a final expression also produces `()`.

An `if` expression takes a `Bool` condition. Use `else if` to test another condition when the
previous one is false.

```nieve
function label(_ early: Bool, _ late: Bool) -> String {
    if early {
        "early"
    } else if late {
        "late"
    } else {
        "on time"
    }
}
```

The words `match`, `for`, `in`, `while`, `break`, `continue`, `return`, `give`, `defer`, `trait`,
`effect`, `effects`, `suspend`, `when`, and `as` are reserved.

Import package members or types using `#![scope::import(module::path, members: [name])]` or
`#![scope::import(module::path, types: [Name])]`.

The design notes also describe proposed features, including variadic and lazy parameters, and
extensible `#:` interpreters. The pages above describe the current frontend.
