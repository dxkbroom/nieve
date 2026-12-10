---
id: nv::syntax::string
aliases: [string, strings, interpolation, raw, multiline, char, bytes]
title: String literals
description: Write strings, characters, bytes, raw and multiline text, and interpolate values.
---

A literal's type comes from its spelling, never from the annotation next to it. Double quotes make
a `String`, single quotes a `Char`, and a `b` prefix makes `Bytes` or a `Byte`.

```nieve
const GREETING = "hello";
const QUOTED = "She said \"ready\".\n";
const SNOWFLAKE = "\u{2744}";
const LETTER = 'a';
const WINDOWS_PATH = r"C:\temp\new";
const PATTERN = r#"say "hi" \d+"#;
const ELF_MAGIC = b"\x7fELF";
const FIRST_BYTE = b'A';
```

## Forms

| Form | Type | Escapes | `\(` interpolation | Spans lines |
| :--- | :--- | :--- | :--- | :--- |
| `"text"` | `String` | string list | yes | no |
| `"""` ... `"""` | `String` | string list and `\` at line end | yes | yes |
| `r"text"`, `r#"text"#` | `String` | none | no | no |
| `r"""` ... `"""` | `String` | none | no | yes |
| `'c'` | `Char` | char list | no | no |
| `b"text"` | `Bytes` | byte list | no | no |
| `br"text"`, `br#"text"#` | `Bytes` | none | no | no |
| `b'c'` | `Byte` | byte list | no | no |

A prefix counts only when it touches the quote: `r "x"` is the type-prefixed text of a type named
`r`. A raw literal keeps every backslash; add `#` marks to include a quote.

## Escapes

| Escape | String | Char | Bytes, `Byte` |
| :--- | :--- | :--- | :--- |
| `\\`, `\n`, `\r`, `\t`, `\0` | yes | yes | yes |
| `\"` | yes | no | yes |
| `\'` | no | yes | yes |
| `\u{...}`, one to six hex digits | yes | yes | no |
| `\xHH`, two hex digits | no | no | yes |
| `\(` | starts a hole | no | no |

A literal escapes only its own delimiter, so `'"'` and `"'"` need no backslash. Any other escape is
`nv::syntax::string_escape`. A surrogate or out-of-range `\u{...}` is the same error. A `Char`
holds exactly one Unicode scalar value (`nv::syntax::char_literal_length`). Byte literals accept
ASCII text and `\x` escapes only.

Source text may not contain raw control characters other than tab and line breaks, or bidi
controls; write them as `\u{...}` (`nv::syntax::string_control_character`,
`nv::syntax::string_bidi_control`). A CRLF line break inside a literal reads as `\n`.

## Multiline strings

```nieve
const POEM = """
    Roses are red,
      violets are blue.
    """;
```

The opening `"""` ends its line and the closing `"""` starts its own. The closing delimiter's
indentation is the margin: it comes off every line, and the line breaks next to the delimiters are
not part of the value. `POEM` is `"Roses are red,\n  violets are blue."`. A line indented less
than the margin is `nv::syntax::string_indent`. A `\` at the end of a line joins it to the next.

## Interpolation

`\(value)` inside a `"..."` or `"""..."""` literal inserts a value. The contents of a hole are
ordinary code. The first expression is the value; labeled arguments after it choose formatting.

```nieve
function row(_ index: Int, _ name: String, _ ratio: Float) -> String {
    "\(index, width: 3, fill: '0') | \(name) | \(ratio, places: 2)"
}
```

Each hole is a call of the `nv::op::interpolate` operation with the literal's builder as the
receiver. The labels are the parameters of the overload the checker picks for the value's type, so
a package adds its own labels by adding an overload. Nothing converts implicitly: a value needs an
overload, which every `Display` type has. See [text types](/docs/syntax/text) for the bundled
labels and for `Display` and `Debug`.

| Problem | Code |
| :--- | :--- |
| The value's type has no overload, such as a struct without `Display` | `nv::semantic::not_interpolatable` |
| A label no overload takes | `nv::semantic::argument_label` |
| `\()` with no value | `nv::syntax::interpolation_empty` |
| A labeled first argument | `nv::syntax::interpolation_value` |
| `"\(s)"` where `s` is already a `String` | `nv::semantic::redundant_interpolation` |
| Three or more `concat` calls on strings | `nv::semantic::concat_chain` |

Use `\(debug(value))` to show a value through its `Debug` impl.

## Typed text

A type before a string chooses what the text builds. Without holes, the checker uses a visible
`literal` callable that returns the type. With holes, or with no such literal, the type implements
`FromInterpolation` and builds the value from its own builder.

```nieve
const NOTES = Markdown "**Ready**";

function caption(_ title: String) -> Markdown {
    Markdown "Title: \(title)"
}
```

The `Markdown` builder escapes interpolated text, so `title` cannot add emphasis or links. A type
without `FromInterpolation` cannot take holes (`nv::semantic::interpolation_target`). A literal
callable receives source text at compile time, so `#:md("a \(x)")` is
`nv::semantic::literal_argument`; write `Markdown "a \(x)"` instead. A type can also check its
fixed text at compile time by implementing `InterpolationSegments`.

## Custom text literals

A module can declare a `literal` that interprets quoted source during compilation. Invoke it with
`#:name("text")` in an expression, including a constant initializer.

```nieve
literal message(_ source: nv::lang::literals::TextLiteral) -> String {
    nv::lang::literals::decode_text(source)
}

function greeting() -> String {
    const HELLO = #:message("hello");
    HELLO
}
```

`TextLiteral` holds the original quoted source and `decode_text` interprets its escapes. If the
body throws, the checker reports the error at the use of `#:`. Interpolated literals with constant
holes also work in constants and attribute arguments.
