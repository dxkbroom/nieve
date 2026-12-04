---
id: nv::syntax::overview
aliases: [syntax, overview]
title: Supported syntax
description: See what the Nieve parser and checker accept today.
---

Use `nieve tree` to inspect concrete syntax and `nieve check` to check files or packages.

- [Operations](operations.md) covers shared verbs, contributions from other packages, and provider
  selection.
- [Declaration documentation](documentation.md) covers attaching Markdown for hover.
- [Function declarations](function.md), [parameters](parameter.md), and [calls](call.md) cover
  labels, defaults, result types, typed `throws`, and `function(...)` types. A `type` alias may
  name a union or a function type.
- [Errors and outcomes](errors.md) covers `throw`, `Never`, `try`, `try_report`, `Option`,
  `Result`, and `Report`.
- [Generics](generics.md) covers angle-bracket type parameters and arguments.
- [Local bindings](let.md) covers `let`, `var`, and `const`.
- [Structs](struct.md) covers fields, initializers, `Self` construction, and field access.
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

Blocks use braces. A final expression supplies the result. `if condition { ... } else { ... }` uses
a `Bool` condition.

Import package members or types using `#![scope::import(module::path, members: [name])]` or
`#![scope::import(module::path, types: [Name])]`.

The design notes also describe proposed features, including variadic and lazy parameters, and
extensible `#:` interpreters. The pages above describe the current frontend.
