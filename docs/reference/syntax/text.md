---
id: nv::syntax::text
aliases: [text, grapheme, display, debug, string-builder, formatting]
title: Text types
description: Count, search and build text, and show values with Display and Debug.
---

`nv::text` has one type per way to read text. `String` is UTF-8 text, `Char` is one Unicode scalar
value, `Grapheme` is one user-perceived character, and `Bytes` is raw data. None converts to
another implicitly. `String`, `Char`, `Grapheme`, `Bytes`, `Markdown`, `Display`, `Debug` and
`debug` come from the prelude.

```nieve
function counts(_ word: String) -> Int {
    let size = word.byte_count();
    let letters = word.char_count();
    word.grapheme_count()
}
```

For `"cafe\u{301}"` the counts are 6 bytes, 5 scalar values and 4 graphemes.

## Reading a string

A `String` is not iterable, because bytes, scalars and graphemes give different answers. Choose one
with `chars()`, `graphemes()` or `bytes()`. Positions are `StringIndex` values, opaque byte
offsets that always fall on a scalar boundary, and there is no integer indexing.

```nieve
function extension(_ name: String) -> Option<String> {
    match name.find(".") {
        .Some(dot) -> name.slice(from: dot, to: name.end_index()),
        .None -> .None,
    }
}
```

| Method | Result |
| :--- | :--- |
| `byte_count`, `char_count`, `grapheme_count`, `is_empty`, `is_blank` | sizes |
| `contains`, `starts_with`, `ends_with`, `find`, `find_last` | searches; find returns `Option<StringIndex>` |
| `start_index`, `end_index`, `slice(from:to:)` | positions; `slice` returns `Option<String>` |
| `split(by:)`, `split_once(by:)`, `lines` | parts; `split_once` returns `Option<StringPair>` |
| `trim`, `trim_start`, `trim_end`, `upper`, `lower` | new strings |
| `replace`, `repeated(times:)`, `pad_start` / `pad_end` | rewrite / pad |
| `strip_prefix` / `strip_suffix` | `Option<String>` when the affix matches |
| `normalize(_:)` | the text in a `NormalForm` (`.Nfc`, `.Nfd`, `.Nfkc`, `.Nfkd`) |

Join parts with `parts.joined(with: sep)` on `Vec<String>` — there is no `sep.join(parts)`.

`Char` has `scalar`, `from_scalar`, `utf8_length`, `is_ascii`, `is_alphabetic`, `is_numeric`,
`is_whitespace`, `digit_value(radix:)`, `upper` and `lower`. `Grapheme "e\u{301}"` is checked
to be exactly one grapheme cluster. `Bytes` is a list of `Byte`; `decode_utf8` returns
`Result<String, Utf8Error>`, and `#:hex("7f 45")` and `#:base64("f0U=")` write byte constants.

## Building text

`nv::text::StringBuilder` is an opaque buffer. It is not in the prelude; import it where you use
it. An interpolated literal uses the same builder.

```nieve
#![scope::import(nv::text, types: [StringBuilder])]

function render(_ rows: Vec<String>) -> String {
    var out = StringBuilder::new(capacity: 256);
    for row in rows {
        out.append(row);
        out.append("\n");
    }
    out.build()
}
```

## Display and Debug

`Display` is how a value reads in text meant for people, and it is what a plain hole uses.
`display` writes into a `StringBuilder`. `Debug` is the structural view for developers, written
through a `DebugWriter`. An empty `impl Debug for T {}` derives it for a struct or enum, and
`#[debug::redact]` on a field shows `<redacted>` instead of its value.

```nieve
#![scope::import(nv::text, types: [StringBuilder])]

struct Point {
    x: Int,
    y: Int,
}

impl Display for Point {
    function display(self, into var out: StringBuilder) -> Unit {
        out.append("(\(self.x), \(self.y))");
    }
}

function describe(_ point: Point) -> String {
    "at \(point)"
}
```

`\(debug(value))` shows any `Debug` value, and `debug(value, pretty: true)` spreads it over lines.
`nv::text::quoted(text)` shows a string with quotes and escapes. Bundled numbers format as
follows: integers in decimal; floats with the shortest text that reads back as the same value,
switching to exponent form below `1e-6` and from `1e21` (the ECMAScript thresholds). `Display`
writes `1` for `1.0`; `Debug` keeps the `.0`.

## Formatting labels

The bundled `interpolate` overloads take these labels:

| Label | Values | Default |
| :--- | :--- | :--- |
| `width` | minimum width in graphemes | `0` |
| `fill` | `Char` used to pad | `' '` |
| `align` | `.Left`, `.Right`, `.Center` | `.Right` for numbers, `.Left` for text |
| `radix` | `.Binary`, `.Octal`, `.Decimal`, `.Hex`, `.HexUpper` (integers) | `.Decimal` |
| `prefix` | `true` adds `0b`, `0o` or `0x` (integers) | `false` |
| `sign` | `true` writes `+` for positive numbers (integers) | `false` |
| `places` | digits after the point (floats) | shortest |

```nieve
function report(_ id: Int, _ mask: Int, _ ratio: Float) -> String {
    "\(id, width: 6, fill: '0') \(mask, radix: .Hex, prefix: true) \(ratio, places: 2)"
}
```

Add labels for your own type by adding an overload:

```nieve
#![scope::import(nv::text, types: [StringBuilder])]

struct Money {
    cents: Int,
}

pub impl nv::op::interpolate for StringBuilder {
    function interpolate(var self, _ value: Money, symbol: String = "$") -> Unit {
        self.append(symbol);
        self.append("\(value.cents)");
    }
}

function price(_ amount: Money) -> String {
    "\(amount, symbol: "EUR ")"
}
```
