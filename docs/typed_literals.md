# Explicit typed literals

Status: preferred explicit syntax and callable model; signature restrictions, tooling protocols and
compile-time eligibility details remain open. This replaces the original expected-type-driven
`FromTextLiteral` proposal. It preserves the original goals of source-aware interpretation,
diagnostics, extensibility and integration with loaders.

The checker supports bundled numeric interpreters and module-level literal callables with one
positional `IntegerLiteral`, `NumberLiteral`, or `TextLiteral` parameter. Explicit literals execute
a checked body when used in an expression, including attribute arguments. Type-prefixed text
selects a visible interpreter by its result type. The bundled default text interpreter supplies
plain `String` literals.
See the [string literals reference](reference/syntax/string.md#custom-text-literals) and the
[numeric literals reference](reference/syntax/numeric.md). The broader signatures and
type-associated forms below describe the proposed extension model.

## 1. Explicit interpretation

`#:Type(...)` or `#:name(...)` invokes a typed literal interpreter during compilation. Both
type-associated and independently named interpreters are supported in the preferred design. The
selected interpreter, not a contextual type annotation, determines the result type.

```text
let text = "1.2.0";             // String
let version = #:Version("1.2.0");
let pattern = #:Regex("^[a-z]+$");
let query = #:Sql<User>("SELECT id FROM users");
let color = #:Color<Rgb>("#ff00aa");
let shortcut = #:KeyboardShortcut("Ctrl+Shift+P");
let port = #:UInt16(8080);
let balance = #:Decimal(19.99);
```

The parser recognizes a generic typed-literal invocation without needing any domain grammar. The
resolver selects the visible literal family; signatures determine argument binding and overload
selection. Annotations and contextual expected types may check compatibility but do not select or
reinterpret literals.

```text
let version: Version = "1.2.0";              // Error: no implicit interpretation
let version: Version = #:Version("1.2.0");   // Error: direct typed literal annotation
let version = #:Version("1.2.0");            // Preferred
```

The restriction on an explicit annotation of a directly initialized binding applies to `let`, `var`
and `const` in the preferred design, even if the annotation is identical. It is an analyzer error,
not a lint. It does not prohibit return types or parameter types, nor annotations on other
expressions.

```text
function default_port() -> UInt16 {
    #:UInt16(8080)
}

var address = widen<UInt16 | String>(#:UInt16(8080));
address = "localhost";
```

`widen` explicitly abstracts a type; it does not convert numeric values. See
[numeric types](numeric_types.md).

## 2. Generics

The target expression supports qualified names and ordinary generic syntax. All non-defaulted
generic arguments are explicit; do not infer them from surrounding expected types or literal
arguments.

```text
let timeout = #:Duration<Seconds>(30);
let color = #:Color<Rgb>("#ff00aa");
let matrix = #:Matrix<Float32>([[1.0, 2.0], [3.0, 4.0]]);
let schema = #:Schema<List<User>>("users.json");
let query = #:postgres_sql<User>("SELECT id FROM users");
```

These domain types illustrate possible package APIs, not a required library inventory. Composite
source-literal parameters need further specification. Defaulted generic arguments are permitted when
declared. Generic constraints and literal family availability drive completion.

## 3. Dedicated callable kind

The earlier standardized `FromTextLiteral` trait would force a fixed signature; it is superseded as
the primary eligibility mechanism by `literal`. Literal callables use our shared signature grammar:
labels, internal parameter names, defaults, overloads, generics and constraints. They execute under
compile-time restrictions and must return a materializable typed value. Exact declaration grammar
and error/diagnostic channels remain provisional.

Type-associated form (unnamed overloads in an implementation):

```text
impl Regex {
    pub literal(
        _ pattern: TextLiteral,
        ignore_case: Bool = false,
        multiline: Bool = false,
    ) -> Self throws RegexDiagnostic;
}

impl Color<Rgb> {
    pub literal(_ hex: TextLiteral) -> Self throws ColorDiagnostic;

    pub literal(
        red: IntegerLiteral,
        green: IntegerLiteral,
        blue: IntegerLiteral,
    ) -> Self throws ColorDiagnostic;
}
```

```text
let regex = #:Regex("^[a-z]+$", ignore_case: true);
let orange = #:Color<Rgb>("#ff8000");
let orange = #:Color<Rgb>(red: 255, green: 128, blue: 0);
```

Independently named form:

```text
pub literal md(_ source: TextLiteral)
    -> Markdown throws MarkdownDiagnostic;

pub literal semver(_ source: TextLiteral)
    -> Version throws VersionDiagnostic;
```

```text
let docs = #:md("Returns the **active** user.");
let version = #:semver("1.2.0");
```

Named interpreters can construct types defined elsewhere without modifying their declaration.
Type-associated extension ownership, import rules and conflicts between type and named literal
identities still need design. Names should follow existing conventions (PascalCase for
type-associated targets, snake_case for named interpreters). No arbitrary parser extensions are
required.

A literal is not an operation dispatched on its first runtime argument; the target is explicitly
selected by `#:`. Ordinary operations and traits can still be used inside its implementation.
Signatures shown without bodies describe implementor contracts, not a proposal for unrestricted
bodyless functions.

## 4. Source-aware and ordinary arguments

A literal author selects which inputs require source fidelity and which accept ordinary compile-time
values.

| Parameter | Semantic input |
| --- | --- |
| `TextLiteral` | Original/decoded text, source span and source mapping |
| `IntegerLiteral` | Exact integer source representation, without default-width conversion |
| `FloatLiteral` | Exact fractional numeric source representation, without binary rounding first |
| `Bool`, `String`, other ordinary types | Compatible compile-time values |
| `ListLiteral`, `MapLiteral` | Candidate source-aware composite forms; not finalized |

`TextLiteral` preserves original source locations across escapes, multiline indentation and
decoding. A literal interpreter can return diagnostics pointing into its arguments. Exact numeric
input must be interpreted before narrowing to a machine numeric type. Ordinary typed value
parameters use normal argument compatibility rules; `#:` does not introduce implicit conversions.

```text
let value = #:BigInt(999999999999999999999999999999);
let price = #:Decimal(0.1);
```

A literal callable receives source text, so its argument cannot contain `\(` holes
(`nv::semantic::literal_argument`). Interpolated typed text, `Sql "select \(id)"`, does not call a
literal: the type implements `FromInterpolation` and builds the value from fixed text parts and
holes at run time, and `InterpolationSegments` can check the fixed parts at compile time. Without
holes, `T "text"` still prefers a visible `literal` that returns `T`.

Overload resolution uses the selected family, labels, arity, generic arguments, source argument
categories and semantic constraints. Do not invoke several parsers as probes and select whichever
accepts the input. Ambiguity is diagnosed; ranking between source-aware and evaluated arguments
needs a formal rule. The interpreter runs only after a callable is resolved (or a tooling request
explicitly selects one).

## 5. Interpretation versus evaluation versus parsing

```text
let a = #:Version("1.2.0");
let b = #=Version.parse("1.2.0");
let c = Version.parse(input);
let d = Version(major: 1, minor: 2, patch: 0);
```

- `#:` selects source-aware literal interpretation; failure is a compilation diagnostic.
- `#=` explicitly evaluates an eligible ordinary callable at compile time.
- `Version.parse(input)` parses an ordinary value with its declared runtime error effects.
  Constant-folding does not turn it into a literal interpreter.
- Ordinary construction builds a value from ordinary arguments.

No requirement that runtime parsers and literal interpreters use unrelated implementations: a
literal can reuse an eligible parser and enrich its errors with source information.

## 6. Composition with attributes

Typed literal values can be passed to compile-time attributes. Attribute evaluation does not imply
contextual literal interpretation.

```text
pub attribute doc(
    _ content: Markdown,
    returns: Option<Markdown> = .None,
    examples: List<Markdown> = [],
) -> DocumentationEffect;

#[meta::doc(
    #:md("Finds a user by their unique identifier."),
    returns: .Some(#:Markdown("The matching user.")),
    examples: [#:md("`find_user(42)`")],
)]
#[meta::since(#:Version("1.2.0"))]
pub function find_user(_ id: Int) -> User;
```

The literal validates Markdown independently; the attribute attaches documentation. Markdown is
permissive: a documentation profile may check heading structure, fence closure, unsupported markup
and symbol links, but parse success does not guarantee identical rendering or link validity.
Code-example analysis and contextual symbol resolution need further work.

## 7. Diagnostics and tooling

`#:` provides a syntax-directed completion entry point: visible literal families and eligible
associated types only. Once resolved, the signature drives named argument completion and generic
constraint suggestions. Source-aware arguments may provide embedded-language validation,
tokenization, highlighting, completion, hover, formatting and navigation. See
[tooling extensions](tooling.md) for the exploratory package-based model.

```text
let value = #:UInt8(256);
// error: integer literal out of range for UInt8
// help: consider UInt16 if a larger range is intended
```

Diagnostics must refer to the source range and origin, not merely the decoded input. IDE services
should also work on incomplete and invalid source. Tooling must not be required for language
correctness: compile-time literal validation runs in `nieve check` independently of optional editor
services.

## 8. Loaders remain distinct

Typed literals materialize typed values; loaders turn resources or values into importable
CodeObjects. They are complementary.

```text
loader sql(_ resource: Resource) -> CodeObject;
loader sql(_ query: Sql) -> CodeObject;

#![scope::import(sql(path("users.sql")), members: [query_users])]
```

Literal declarations do not automatically become loaders, and using a literal need not import new
symbols.

## 9. Open decisions

Interpolated literals are settled: they lower to `FromInterpolation` builders, not literal calls
(`4). Still open: exact literal declaration grammar, type-associated extension/coherence policy,
source-aware argument types, eligibility and materializability, composite literals,
error-to-diagnostic
conversion, overload ranking, default evaluation, phase order, imports and bootstrap availability,
and language-service registration. The syntax direction and separation from expected-type-driven
interpretation are accepted; domain types and callback APIs remain illustrative.

See [compile-time evaluation](comptime.md), [callables](callables.md), [attributes](attributes.md)
and [tooling extensions](tooling.md).
