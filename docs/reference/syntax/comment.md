---
id: nv::syntax::comment
aliases: [comment, comments]
title: Line comments
description: Start a line comment with two slashes.
---

Use `//` to comment through the end of the line. A comment can occupy a whole line or follow code on the same line. For a comment spanning several lines, begin each line with `//`.

## Example

```nieve
// Return the supplied value.
function identity(_ value: Int) -> Int {
    value // The return value of the block.
}
```
