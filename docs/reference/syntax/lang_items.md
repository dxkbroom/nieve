---
id: nv::syntax::lang_item
aliases: [lang_items, compiler::lang]
title: Bundled language roles
description: How bundled declarations identify the types used by control flow.
---

The bundled `nv` package uses `#[compiler::lang("role")]` to identify types the checker needs.
The role follows the declaration if its name changes. User packages cannot supply language roles.

| Role | Used by |
| --- | --- |
| `result` | The result type of `try`, `try_report`, and a `defer` exit binding |
| `report` | The error payload of `try_report`, report-aware `throw`, and opaque report patterns |
| `iterator` | Iteration over a value that can supply the next item |
| `iterable` | Iteration over a value that supplies an iterator |
| `iterator_next` | The method that advances an iterator |
| `from_elements` | Collection construction from elements |
| `from_entries` | Collection construction from key-value entries |
| `entry` | The type of a key-value entry |
| `equals` | The operation used by constant patterns |
| `less_than` | The bundled ordering operation |
| `equatable`, `hashable` | Traits for equality and hashing |
| `provided_by` | The attribute that links an operation to a trait |
| `derive_template` | The attribute that marks a trusted template for an empty trait impl |
| `memberwise_initializer` | The template that provides a constructor from a struct's fields |
| `bool_true`, `bool_false` | The declared cases used by Boolean match coverage |
| `non_suspending`, `infallible` | Bounds on a trait's associated effects |
| `default_integer` | The default type of an integer literal |
| `default_fractional` | The default type of a fractional literal |
| `default_elements` | Element literals with neither a type prefix nor an expected type |
| `default_entries` | Entry literals with neither a type prefix nor an expected type |
| `documentation` | The attribute that supplies declaration documentation |
| `lint_allow`, `lint_warn`, `lint_deny` | The attributes that change a lint's level |
| `diagnostic_level` | The attribute that sets a diagnostic declaration's default level |
| `default_text_literal`, `default_char_literal`, `default_bytes_literal` | The literals behind `"..."`, `'c'` and `b"..."` |
| `documentation_literal` | The `Markdown` literal used by documentation attributes |
| `display`, `debug` | The traits a plain hole and `debug(value)` use |
| `interpolation_builder`, `from_interpolation` | The builder and target traits of interpolated literals |
| `interpolation_segments` | The trait that checks a typed literal's fixed text at compile time |

The bundled operators `errors_of` and `without_errors` describe callback effects in
signatures. The `most_specific_overload` attribute enables specificity ranking for
the bundled Report overloads. `compiler::intrinsic` names the implementation hook
of a bodyless declaration.

The roles `widen`, `convert`, `narrow` and `provide` identify the bundled callables.
The roles `exit` and `cause` identify the execution outcome types `Exit` and `Cause`.
