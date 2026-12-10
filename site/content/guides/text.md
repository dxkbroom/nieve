---
title: Work with text
description: Build strings with interpolation, format numbers, and choose how to read text.
---

Put values into text with `\(...)`. Any value whose type implements `Display` works, and the
numbers, `Bool`, `Char` and `String` already do.

```nieve
function greeting(_ name: String, _ visits: Int) -> String {
    "hello \(name), this is visit \(visits)"
}
```

Labels after the value choose formatting. They are ordinary parameters of the `interpolate`
overload for that type, so completion in the editor lists them.

```nieve
function row(_ index: Int, _ name: String, _ ratio: Float) -> String {
    "\(index, width: 3, fill: '0') | \(name, width: 10) | \(ratio, places: 2)"
}
```

For your own types, implement `Display` once and every hole can show them. Use `\(debug(value))`
when you want the structure instead; an empty `impl Debug for Point {}` writes that for you.

```nieve
#![scope::import(nv::text, types: [StringBuilder])]

struct Point {
    x: Int,
    y: Int,
}

impl Debug for Point {}

impl Display for Point {
    function display(self, into var out: StringBuilder) -> Unit {
        out.append("(\(self.x), \(self.y))");
    }
}

function show(_ point: Point) -> String {
    "\(point) is \(debug(point))"
}
```

Long text reads better as a multiline literal. The closing `"""` sets the margin that comes off
every line. Use a raw literal, `r"..."`, when the text is full of backslashes.

```nieve
function usage(_ tool: String) -> String {
    """
    Usage: \(tool) [options]
      --help    show this message
    """
}

const PATTERN = r"\d+\.\d+";
```

A string does not choose between bytes, scalar values and graphemes for you. Ask for the one you
mean: `byte_count()` for storage, `char_count()` for Unicode scalars, `grapheme_count()` for what a
reader counts, and `chars()`, `graphemes()` or `bytes()` to iterate.

Text with rules of its own can get its own type. `Markdown "Saved \(name)."` escapes `name` so it
cannot add formatting.

See the [string reference](/docs/syntax/string) and [text types](/docs/syntax/text).
