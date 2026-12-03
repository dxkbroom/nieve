---
id: nv::syntax::string
aliases: [string, strings]
title: String literals
description: Write single-line strings and Unicode escapes.
---

A double-quoted literal has type `String`. Write Unicode characters directly or use `\u{...}` with
one to six hexadecimal digits for a Unicode scalar value.

```nieve
const ZONE = "cold";
const MESSAGE = "She said \"ready\".\n";
const SNOWFLAKE = "\u{2744}";
```

The escape sequences are `\"` for a quote, `\\` for a backslash, `\n` for line feed, `\r` for
carriage return, `\t` for tab, and `\0` for NUL. The checker diagnoses invalid escapes and
incomplete strings.
