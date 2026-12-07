---
id: nv::syntax::package
aliases: [project::package]
title: Package declaration
description: Sets the name of the package in `package.nv`. Other packages use this name to refer to it.
---

Use `project::package` in the package's `package.nv` file to give the package a name. A workspace
dependency refers to the declared name. When the declaration is omitted, Nieve uses the package
directory's name.

## Example

```nieve
#![project::package(app)]
```

Use [workspace dependencies](dependency.md) to list the other packages that this package uses.

The optional `permissions:` argument records requests for `.LangItems` or `.Intrinsics` from a
trusted package. Writing a permission in a user package's manifest leaves it untrusted.
