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

`nv::lang::project` declares the manifest attributes. The package graph reads them before source
modules are analyzed.

The optional `permissions:` argument records requests for `.LangItems` or `.Intrinsics`. The
compiler honors requests from the bundled package and from explicitly registered host packages
with a matching manifest. An ordinary user package cannot grant itself compiler permissions.
