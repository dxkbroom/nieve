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

The compiler recognizes `meta::doc` and `#:md` during analysis. The bundled `nv` sources use the
same syntax.
