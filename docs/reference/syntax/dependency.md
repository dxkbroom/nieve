---
id: nv::syntax::dependency
aliases: [project::dependency]
title: Workspace dependency
description: "Adds a named dependency in `package.nv`. The `source: workspace()` argument resolves it in the current workspace."
---

Use `project::dependency` in a package's `package.nv` file. The first argument is the name declared
by the dependency's [package declaration](package.md).

## Example

```nieve
#![project::dependency(imaging, source: workspace())]
```

The declared `DependencySource` case `.Workspace` also selects the current workspace.
