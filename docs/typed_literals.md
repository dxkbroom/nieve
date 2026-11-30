# Typed literals

Nieve should support contextually interpreted text literals whose semantic type can differ from `String`. Domain-specific syntax is validated during compilation without requiring a special prefix at every use.

```nieve
let text: String = "1.2.0"
let version: Version = "1.2.0"
let pattern: Regex = "^[a-z]+$"
let query: Sql = "SELECT id FROM users"
let color: Color = "#ff00aa"
let shortcut: KeyboardShortcut = "Ctrl+Shift+P"
```

The expected type comes from the declaration, parameter or other typing context. The lexer still recognizes ordinary text literal syntax; semantic interpretation determines the domain.

```nieve
attribute doc(_ content: Markdown) -> DocumentationEffect {
    return DocumentationEffect(content)
}

#[meta::doc("Returns the **active** user.")]
#[meta::since("1.2.0")]
function get_user() -> User? {
    // ...
}
```

## Literal interpretation versus conversion

A compile-time literal is not an arbitrary runtime string. Runtime parsing may fail and should use an explicit fallible conversion rather than silently applying literal interpretation.

```nieve
let version: Version = "1.2.0"
let input = stdin.read_line()
let parsed = Version.parse(input)
```

A proposed contract separates literal interpretation from Rust-inspired `Into` and `TryInto` value conversions.

```nieve
trait FromTextLiteral {
    function from_literal(_ literal: TextLiteral)
        -> Result<Self, LiteralDiagnostic>
}
```

`TextLiteral` conceptually provides decoded text, original source span and source mapping for escapes and multiline indentation. Literal implementations run under constrained compile-time rules.

## Tooling

A type may supply validation, tokenization, completion, hover, formatting and navigation for its embedded language. Diagnostics should map precisely to the original literal source. Hosts and libraries may provide these capabilities without extending the Nieve parser grammar.

| Type | Example tooling |
| --- | --- |
| Version | Version grammar validation |
| Regex | Pattern validation and completion |
| Markdown | Documentation formatting and configured lint rules |
| Sql | Syntax validation; schema-aware completion if schema is supplied |
| RoutePattern | Route parameter validation |
| AssetPath | Host resource completion |

Markdown is permissive; any enforced subset or style must be explicitly defined. SQL syntax validation alone does not guarantee schema correctness or safe runtime query construction.

## Overloads

Do not choose unrelated overloads merely because their literal parser happens to accept the input. Prefer deterministic expected-type resolution. A default String preference when otherwise equally applicable is a proposal; ambiguous interpretations should be diagnosed. Explicit literal type ascription remains to be designed.

## Loaders

```nieve
loader sql(_ resource: Resource) -> CodeObject {
    // ...
}

loader sql(_ query: Sql) -> CodeObject {
    // ...
}

#![scope::import(sql(path("users.sql")), members: [query_users])]
```

Typed literals interpret source syntax; loaders interpret inputs into importable semantic interfaces. They are complementary, not interchangeable.

## Open decisions

Exact literal trait API, materializable representation, explicit type ascription, overload ranking, compile-time parser eligibility, interpolation semantics and language-service registration. The domain types above are examples, not an inventory of mandatory standard-library types.
