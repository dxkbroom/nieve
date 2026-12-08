---
id: nv::syntax::string
aliases: [string, strings]
title: String literals
description: Write single-line strings and Unicode escapes.
---

A double-quoted literal uses the bundled default text interpreter and has type `String`. Write
Unicode characters directly or use `\u{...}` with one to six hexadecimal digits for a Unicode
scalar value.

```nieve
const ZONE = "cold";
const MESSAGE = "She said \"ready\".\n";
const SNOWFLAKE = "\u{2744}";
```

The escape sequences are `\"` for a quote, `\\` for a backslash, `\n` for line feed, `\r` for
carriage return, `\t` for tab, and `\0` for NUL. The checker diagnoses invalid escapes and
incomplete strings.

## Custom text literals

A module can declare a `literal` that interprets quoted source during compilation. Invoke it with
`#:name("text")` in an expression, including a constant initializer. Use a qualified name to
call a public literal from another module. Generic literals take explicit type arguments such as
`#:name<Int>("text")`.

```nieve
literal message(_ source: nv::lang::literals::TextLiteral) -> String {
    nv::lang::literals::decode_text(source)
}

function greeting() -> String {
    const HELLO = #:message("hello");
    HELLO
}
```

`TextLiteral` holds the original quoted source. `decode_text` interprets its escapes, and the
literal's return type determines the type of the resulting expression. If the body throws, the
checker reports the error at the use of `#:`. Literal bodies can use the compiler's supported
constant operations. Evaluation limits apply to nested calls as well as individual expressions.

## Type-prefixed text

Write a type before a string to select a text literal callable that returns that type. The checker
prefers an interpreter declared alongside the type and also considers interpreters in the current
module. This works with qualified types and explicit type arguments.

```nieve
const LABEL = String "ready";
const NOTES = nv::text::Markdown "**Ready**";
```

The bundled Markdown interpreter also has the explicit spelling `#:md("**Ready**")`. Both
spellings produce a `Markdown` value whose `source` holds the decoded text. The bundled
`nv::text::StringBuilder` type holds a `Vec<String>` of parts.
