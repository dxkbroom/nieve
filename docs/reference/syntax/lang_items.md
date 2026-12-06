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
