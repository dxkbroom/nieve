---
id: nv::syntax::copo
aliases: [copo, project::copo]
title: Copo declaration
description: Sets the name of the copo in `copo.nv`. Other copos use this name to refer to it.
---

A **copo** is a Nieve package. Declare its name in `copo.nv` with `project::copo`. A workspace
dependency refers to the declared name. When the declaration is omitted, Nieve uses the copo
directory's name.

A workspace has a `workspace.nv` marker and one directory per copo. Each copo keeps its
modules under `src/`. For example, `sys/src/env.nv` defines `sys::env`.
Run `nieve check` with the workspace directory or its `workspace.nv` to check all members.
Nieve discovers copos directly under the root and in `copos/` or `packages/`.

## Example

```nieve
#![project::copo(app)]
```

Use [workspace dependencies](dependency.md) to list the other copos that this copo uses.

`nv::lang::project` declares the manifest attributes. The copo graph reads them before source
modules are analyzed.

The optional `permissions:` argument records requests for `.LangItems` or `.Intrinsics`. The
compiler honors requests from the bundled copo and from explicitly registered host copos
with a matching manifest. An ordinary user copo cannot grant itself compiler permissions.
