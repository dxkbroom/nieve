---
id: nv::syntax::documentation
aliases: [documentation, doc, meta::doc]
title: Declaration documentation
description: Attach Markdown documentation to a Nieve declaration.
---

Attach `#[meta::doc(#:md("…"))]` immediately before a declaration. The Markdown supplies prose. The
signature supplies types, labels, and defaults. Structs can also carry a documentation attribute.

## Example

```nieve
#[meta::doc(#:md("Returns the **minimum** number of attempts."))]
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

`#:md("…")` supplies a Markdown argument. One documentation attribute is allowed on each
supported declaration.
