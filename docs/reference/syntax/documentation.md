---
id: nv::syntax::documentation
aliases: [documentation, doc, meta::doc]
title: Declaration documentation
description: Attach Markdown documentation to a Nieve declaration.
---

Write `///` immediately before a declaration to attach Markdown documentation. The Markdown supplies
prose. The signature supplies types, labels, and defaults. Parameters, fields, and enum variants can
also carry documentation.

## Example

```nieve
/// Returns the **minimum** number of attempts.
///
/// Used when no retry policy is specified.
pub function minimum_attempts() -> Int {
    1
}
```

For an operation, attach documentation to the declaration to explain the shared verb. Attach
documentation to an overload to describe what that form does. Hover on a resolved operation call
shows the selected signature, its provider, and the available documentation.

`meta::doc` is declared in `nv::lang::meta` as `pub attribute doc(_ text: Markdown);`.
The declaration supplies the argument type, completion signature, and hover text for the attribute.
Go to definition on the annotation opens the bundled declaration. The fully qualified
`nv::lang::meta::doc` and the existing `nv::meta::doc` spelling also work.

Each group of `///` lines expands to a single `#[meta::doc(#:md("…"))]` attribute. The lines
are joined with newlines, and one optional space after each marker is removed. Use an empty
`///` line for a Markdown paragraph break. Remaining indentation, quotes, and backslashes are
preserved. `////` starts an ordinary line comment.

Use the explicit attribute when the documentation is a computed Markdown value or when
documenting a module with `#![meta::doc(#:md("…"))]`. One documentation attribute is allowed
on each supported declaration.
