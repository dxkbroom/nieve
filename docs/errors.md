# Absence, typed errors, execution outcomes and diagnostics

The current frontend is documented in [errors and outcomes](reference/syntax/errors.md). This note
is the broader design; examples here are proposals unless the reference already covers them.

Status: detailed working design. The user favors explicit Option/Result/Exit values, inferred or
explicit typed throws, try/try_report, semantic inlay hints and foundational structured diagnostics.
Exact grammar, representation and resource/concurrency integration remain open. This is a revised
working document; examples are proposals unless stated otherwise.

## 1. Separate the concepts

An absent value, a failed computation, a defect, cancellation and a resource's finalization are not
the same thing. Nieve should represent them distinctly rather than using universal nulls or
unchecked exceptions for every situation.

| Concept | Preferred representation |
| --- | --- |
| Absence | `Option<T>` |
| Empty successful value | `Unit` |
| No normal return | `Never` |
| Explicit success/failure value | `Result<T, E>` |
| Fallible computation | `T throws E` |
| Error occurrence with context | `Report<E>` |
| Complete execution outcome | `Exit<T, E>` |
| Composition of execution failures | `Cause<E>` |
| Source-oriented message | `Diagnostic` |
| Uninitialized binding | Analyzer state, not a runtime sentinel |
| Missing field | Structural absence, not universal undefined |

These names are preferred directions, not a frozen core-library ABI. The language should remain
embeddable: failures need structured semantic identities, and hosts need to distinguish guest
outcomes from runtime infrastructure failures.

## 2. Absence without universal null (preferred)

```nieve
enum Option<T> {
    Some(T),
    None,
}
let name: Option<String> = .Some("snow");
let nickname: Option<String> = .None;
let display = match nickname {
    .Some(value) => value,
    .None => "Anonymous",
};
```

`Option` and `Result` in `nv::outcome` (and the prelude) are these enums, not opaque primitives.
Construction uses `.Some(x)` / `.None` and `.Ok(value)` / `.Err(error)` when the expected type is
known, and `Option::Some(x)` / `Option::None` otherwise. Inherent methods live in `impl` blocks:
`is_some`, `is_none`, `unwrap_or`, `or_throw`, and `map` on `Option`; `unwrap_or`, `or_throw`,
`map`, and `map_err` on `Result`. Call them as `nickname.unwrap_or("Anonymous")` or
`Option::unwrap_or(nickname, "Anonymous")`. User-defined enums use the same commas,
payloads, and construction: `Color::Blue`, `Slot::Filled(7)`, and `.None` when the expected type is
known. Pattern matching is still out of scope. Prefer explicit `Option<T>` over implicit nullable
references. Use PascalCase variants and snake_case ordinary members. `T?` shorthand remains open;
initially evaluate the explicit form without adding optional operators. No universal `null` or
`undefined` is preferred, although existing sources still illustrate them. A missing structural
property may need separate presence metadata when exchanging data with a host.

```nieve
struct UserUpdate {
    nickname: Option<Option<String>>,
}
// None: leave unchanged; Some(None): remove; Some(Some(name)): replace.
```

### Inspirations

Tony Hoare described the introduction of null references as his billion-dollar mistake. The
underlying design problem is uncontrolled absence, not the ability to model absence at all.

Rust models absence as a sum type:

```rust
let name: Option<String> = Some("snow".into());
let display = name.as_deref().unwrap_or("Anonymous");
```

Kotlin statically distinguishes nullable types, with safe access and Elvis fallback:

```kotlin
val display = user?.profile?.name ?: "Anonymous"
```

Swift uses Optional and optional chaining:

```swift
let display = user?.profile?.name ?? "Anonymous"
```

JavaScript has distinct null and undefined values, and property presence is a separate issue:

```javascript
const missing = {};
const explicit = { name: undefined };
Object.hasOwn(missing, "name"); // false
Object.hasOwn(explicit, "name"); // true
```

Take Rust's explicit tagged absence and Kotlin/Swift's static checking. Avoid proliferating special
null operators initially; named operations or match expressions provide the same basic behavior.
Preserve foreign distinctions through adapters rather than polluting every Nieve value with host
sentinels. Nested options and explicit presence types can model patch semantics. The standard API
should distinguish eager defaults from lazy fallback callbacks.

## 3. Error values and native typed throws (preferred)

Errors should have independently reusable semantic identities and structured payloads. A dedicated
`error` declaration is illustrative; ordinary types with a validated error protocol might suffice.

```nieve
error FileNotFound { path: Path }
error PermissionDenied { path: Path }
error InvalidConfig {
    message: String,
    span: SourceSpan,
}

type FileError = FileNotFound | PermissionDenied;

function read_file(_ path: Path) -> Buffer throws FileError {
    // ...
}
function parse_config(_ content: Buffer) -> Config throws InvalidConfig {
    // ...
}
function load_config(_ path: Path) -> Config {
    path |> read_file() |> parse_config()
}
```

The last declaration infers `throws FileNotFound | PermissionDenied | InvalidConfig`. No
hand-written aggregate enum, wrapper conversion or `Into` implementation should be needed merely to
propagate errors from composed calls. Error aliases are union aliases rather than new wrapper
identities. `throw` terminates the successful control-flow path and introduces a typed failure
effect.

```nieve
function parse_port(_ value: Int) -> Int throws InvalidPort {
    if less_than(value, 0) { throw(InvalidPort(value: value)); }
    if greater_than(value, 65535) { throw(InvalidPort(value: value)); }
    value
}
```

The example uses the experimental named-operation vocabulary from `callables.md`; symbolic
computational operators are now rejected.

### Inference versus contracts

The current checker infers escaping errors when a function or initializer omits its `throws` clause,
including a union such as `throws FileNotFound | PermissionDenied`. Write `throws Never` to require
that no typed error escapes. A declared `throws` clause is a ceiling: `throws A | B` allows those
types, a subset is fine, and an error outside the clause is `nv::semantic::escaping_error`. Hover
includes the inferred clause, and enabling LSP inlay hints displays it at the declaration. A call to
`throw` is an ordinary call with type `Never`. `Never` inhabits every type in expression position,
so `throw(...)` is accepted wherever a value of type `T` is required, including `if` tails,
arguments, and annotated bindings. It does not erase the thrown error. A call to `throw` ends that
control-flow path. Later statements on that path receive an unreachable-code warning. Default and
constant expressions still cannot throw.

Explicit contracts should be validated against all escaping errors, including relevant cleanup
failures. An infallible contract must reject unhandled typed failures.

Public inferred contracts are convenient but can accidentally change when internals evolve. Exported
APIs need stable descriptors and compatibility checking; explicit public contracts or a lint
requiring them are possible. Decide union normalization, nominal identity, generic effect variables,
recursive inference, separate compilation, effect subtyping and whether non-error types can be
thrown. Return-type-only overloads and effect-only overloads are not settled.

## 4. Why not copy existing error models exactly?

### Rust: explicit Result and propagation

```rust
use std::io;
#[derive(Debug)]
enum LoadError { Io(io::Error), Parse(std::num::ParseIntError) }
fn load(path: &str) -> Result<i32, LoadError> {
    let input = std::fs::read_to_string(path).map_err(LoadError::Io)?;
    input.trim().parse().map_err(LoadError::Parse)
}
```

Rust's Result is an ordinary value; `?` provides explicit propagation and can convert errors through
appropriate traits. Libraries such as thiserror, anyhow and error-stack address ergonomics or
reporting. Take typed failure and algebraic results; avoid forcing an aggregate error type and
conversion boilerplate on each composed function. Do not require `?` on every fallible call under
the preferred inference model.

### Kotlin: nullable types, exceptions, Result and rich errors proposal

```kotlin
fun parse(input: String): Int = input.toInt()
val result = runCatching { parse("bad") }
```

Kotlin's ordinary exception model is not an inferred closed error union; `Result` and `runCatching`
are library-level facilities. Kotlin's Rich Errors KEEP-0441 discussions are a particularly relevant
language-design inspiration: independently declared errors, error unions and propagation/chaining.
Proposal syntax has evolved; the following is illustrative of the proposal direction, not stable
Kotlin:

```kotlin
// Proposal-style, not ordinary stable Kotlin syntax.
error object NotFound
error object PermissionDenied
fun loadUser(id: String): User | NotFound | PermissionDenied
```

The newer discussion includes a `|.` chaining idea. Take independent errors and union composition;
do not necessarily adopt a special success-chaining operator. Arrow Raise is a separate library
inspiration:

```kotlin
// Arrow Raise DSL, with the relevant Arrow imports.
val result = either {
    val user = findUser(id).bind()
    user.name
}
```

Take a delimited typed-error context, but avoid requiring `.bind()` for every native call. Kotlin's
cancellation semantics also caution against indiscriminately catching all exceptions at a normal
recoverable-error boundary.

### Zig: error sets, error unions and defer

```zig
const ReadError = error{NotFound, PermissionDenied};
fn load() ReadError!u32 {
    const value = try readValue();
    return value;
}
```

Zig supports inferred error sets and typed error unions. Errors are named tags, not arbitrary
structured payloads; additional diagnostics can be returned through another mechanism. Take
inference, compact error composition and deterministic cleanup. Do not constrain Nieve errors to
payload-free tags or require an out-parameter for rich diagnostics.

### Swift: typed throws

```swift
enum ParseError: Error { case invalid }
func parse(_ text: String) throws(ParseError) -> Int {
    guard let value = Int(text) else { throw .invalid }
    return value
}
let value = try parse("42")
```

Swift 6 typed throws (SE-0413) establishes a concrete thrown error type; it is not the same as
Nieve's proposed automatically composed arbitrary union of error types. Take native typed throwing
and callable contracts, but consider implicit propagation rather than mandatory `try` at every
invocation.

### Effect (TypeScript): success, failure and requirements

```typescript
import { Effect } from "effect";
const program = Effect.gen(function* () {
  const data = yield* readFile(path);
  return yield* parseConfig(data);
});
const outcome = Effect.exit(program);
```

Effect tracks `Effect<A, E, R>` and distinguishes typed failures from defects and interruption. Take
composed typed errors, contextual requirements, structured outcomes and resource scopes. Do not
require every direct Nieve call to construct a lazy Effect value or use `yield*`. First-class
suspended/lazy computations are a separate design question. A call's potential suspension and its
effect requirements should be available to the analyzer even if not written at every call site.

## 5. Throws and Result are related, not identical (preferred)

A `T throws E` callable describes a computation with a success type and a typed failure path.
`Result<T, E>` describes a materialized data value with two alternatives. The conceptual outcome may
be lowered to a tagged result internally, but the source-level call does not necessarily return a
Result value.

```nieve
function parse_int(_ input: String) -> Int throws ParseError { /* ... */ }
let value = parse_int("42"); // Int; failure propagates
let outcome = try(parse_int("42")); // Result<Int, ParseError>
```

Why retain both? A computation can propagate by default, while explicit values allow collecting,
storing, retrying, transporting and inspecting failures without exiting the surrounding computation.

```nieve
let values = inputs |> map { parse_int(it) };
// List<Int>; first escaping failure interrupts the computation.
let outcomes = inputs |> map { try(parse_int(it)) };
// List of result values; each input can be evaluated independently.
```

This assumes effect-polymorphic `map`; its exact generic contract remains open. The language should
not need a parallel collection of `try_map`, `async_map`, and capability-aware functions solely
because callbacks have effects.

A function can explicitly return `Result` when failure is part of its data model:

```nieve
struct ImportRecord {
    filename: String,
    outcome: Result<Document, ImportError>,
}
```

An explicit Result should not automatically unwrap in an ordinary pipeline. `or_throw()` on
`Result` puts the `Err` payload back on the throw channel; `or_throw(error)` on `Option` raises
the given error when the value is `None`. If `map`'s transform throws, those errors propagate as
ordinary thrown types. The report-preserving conversion contract needs specification.

## 6. Intrinsic failure introduction and handling (preferred)

The earlier `capture` expression is superseded by `try()` and `try_report()`. `throw()` is an
intrinsic callable returning Never, not a special statement. All use ordinary invocation syntax;
compiler privileges attach to resolved identity, not name. Typed expected failures propagate
implicitly at ordinary calls; defects and cancellation are not expected errors.

```text
function throw<E>(_ error: E) -> Never throws E;
function throw<E>(_ report: Report<E>) -> Never throws E;
function try<T, effect E>(
    _ action: deferred T effects E,
) -> Result<T, errors_of(E)>
effects without_errors(E);
function try_report<T, effect E>(
    _ action: deferred T effects E,
) -> Result<T, Report<errors_of(E)>>
effects without_errors(E);
```

Until `effect E` exists, `try` is shipped as an intrinsic next to `throw`: `try(parse_int(input))`
and `try { parse_int(input) }` both return `Result<T, E>` and remove those errors from the caller's
`throws` set. `deferred T` stays an internal convention, not source syntax. Generic E in throw
represents an expected-error type; in try it is an effect set. Valid error constraints, Report
overload disambiguation, and exact effect-kind grammar remain open. Throwing an existing report
preserves its provenance instead of wrapping it in another occurrence. No ordinary throw(Cause)
overload: users must not manufacture cancellation/defects by throwing domain errors.

```text
function load_settings(_ path: Path) {
    try_report {
        path |> read_file() |> parse_config() |> validate_config()
    }
}

// Inferred (assuming each stage's indicated contract):
// suspend function load_settings(_ path: Path)
//     -> Result<Config, Report<FileError | ParseError | ValidationError>>
// requires filesystem;
```

`try(action)` returns the plain domain error for a single expected failure; `try_report(action)`
returns its report. Both retain suspension and contextual requirements. `exit(action)` is a
candidate broader outcome observer, primarily at managed boundaries, not a way for a cancelled task
to resume normal execution. Explicit Result data never automatically propagates. The precise
representation for compound expected failures remains open: do not discard secondary errors,
collapse sequential/parallel structure into a single error, or convert defects/cancellation into
recoverable expected errors. The signatures describe the single-failure case until this policy is
decided. See effects.md.

## 7. Implicit propagation and pipelines

```nieve
function load_config(_ path: Path) -> Config {
    path |> read_file() |> parse_config() |> validate_config()
}
```

Each stage contributes its ordinary callable effects. The pipeline inserts or places a value; it
does not automatically unwrap Result/Option/Task. No distinct error pipeline operator is needed. The
analyzer should track failure edges and suspension points, and provide hints analogous to Kotlin IDE
suspend-call hints.

```text
load_config(path: Path) → Config
  throws FileError | ParseError | ValidationError
  requires filesystem
    path
      |> read_file()        [suspends · FileError]
      |> parse_config()     [ParseError]
      |> validate_config()  [ValidationError]
```

Hints are projections of semantic information, not a correctness mechanism. CLI analysis and
documentation must expose the same information without an IDE. Public effect contracts, effect
changes and infallible contexts remain checkable.

Suspension is a distinct effect; adopting implicit typed failure does not by itself settle
async/await, task materialization, structured concurrency or scheduling. Kotlin coroutine
scopes/jobs/deferred/flows/channels and Effect scopes/layers are further inspirations, not defined
APIs here.

## 8. Reports and diagnostics as foundational infrastructure

Miette and error-stack solve different but complementary problems. Nieve should standardize their
underlying concepts instead of forcing every ecosystem to construct incompatible reporting systems.

- Error: programmatically meaningful classification/payload.
- Report: occurrence of an error with context, provenance and attachments.
- Diagnostic: structured message for humans and tools, possibly with source labels and fixes.
- Cause: composition of failure occurrences, defects and cancellation.

An error value can exist without ever being thrown. Throwing it can create or propagate a report
envelope. A function's public `throws InvalidPort` contract need not spell `Report<InvalidPort>`;
the runtime can carry occurrence context separately. `Report<E>` lives in `nv::outcome` and is in
the prelude. Construct it with `Report::new(error)`. `try_report(action)` is to `Report` what `try`
is to the raw error: it returns `Result<T, Report<E>>`. `throw` of a `Report<E>` preserves
provenance and escapes `E`, not `Report<E>`. Decide whether all throws allocate envelopes or
whether the representation is lazy/compact. An end-to-end host script that loads config this way
lives in `examples/host/scripts/load_config.nv` (`nieve check` it with
`--host examples/host/files`).

### Rust inspirations in their native language

```rust
use thiserror::Error;
#[derive(Debug, Error)]
#[error("invalid port: {value}")]
struct InvalidPort { value: i64 }
```

```rust
use anyhow::{Context, Result};
fn load(path: &str) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("loading {path}"))
}
```

```rust
use error_stack::{Report, ResultExt};
// Assume LoadError implements the required error/context contract.
fn load(path: &str) -> Result<String, Report<LoadError>> {
    std::fs::read_to_string(path)
        .change_context(LoadError)
        .attach(format!("path: {path}"))
}
```

```rust
use miette::{Diagnostic, NamedSource, SourceSpan};
use thiserror::Error;
#[derive(Debug, Error, Diagnostic)]
#[error("invalid server port")]
#[diagnostic(code(config::invalid_port), help("choose a valid TCP port"))]
struct InvalidPort {
    #[source_code]
    src: NamedSource<String>,
    #[label("outside the valid range")]
    span: SourceSpan,
}
```

Take convenient typed classifications from thiserror, context from anyhow, typed attachments and
classification changes from error-stack, and structured source rendering from Miette. Avoid
requiring separate derive/macro stacks or a universal erased error type for routine propagation.
Examples illustrate the library designs; exact dependency-version APIs are not pinned or compiled in
this draft.

## 9. Report model (preferred API direction)

Report<E> is the typed diagnostic occurrence associated with a thrown E. It preserves current
classification, underlying error history, typed attachments, source metadata and related diagnostic
information. It is not Cause, which describes composition of multiple failures. Storage and
allocation strategy remain implementation choices. Reports are immutable from the programmer's
perspective; enrichment returns a report, potentially using structural sharing.

```nieve
let report = Report::new(ConfigError::Invalid)
    .attach("Unable to initialize configuration")
    .attach_opaque("internal-id");
throw(report);
```

Preferred API candidates: `error()` returns current typed E; `attach(value)` adds printable typed
metadata; `attach_opaque(value)` adds inspectable non-default-rendered metadata;
`change_context(error)` changes exposed error type while preserving underlying history; `find<T>()`,
`contains<T>()`, `frames()` inspect typed history. The exact iteration/ordering and attachment
constraints remain open. Opaque is not equivalent to secret or safe to export: host redaction still
applies.

```text
function initialize() -> Config {
    match try_report(read_config()) {
        .Ok(config) => config,
        .Err(report) => throw(
            report.change_context(StartupError::InvalidConfig)
                .attach("During application startup"),
        ),
    }
}

// Inferred (assuming read_config needs filesystem and may suspend):
// suspend function initialize() -> Config
// throws StartupError
// requires filesystem;
```

A userland helper can implement contextual translation with try_report/throw and lazy replacement
error construction. Its full effect signature must include effects of that lazy error constructor,
not merely replace the original error set. Prefer automatic inexpensive source metadata and
available trace correlation; full backtraces and expensive diagnostic capture are host policy.
Formatting is separate from storage. Expected errors used in normal parsing/control flow need not
allocate or render expensive stacks. Native Rust error reports must be converted into structured
guest-compatible values rather than injected as objects.

Miette-style diagnostic attributes can associate code/message/help with an error declaration;
reports can attach labeled source spans, suggestions and typed metadata. Renderer, redaction,
diagnostic serialization and cross-boundary policy are separate concerns. See the next section for
diagnostic schema and examples (historical syntax may differ).

## 10. Diagnostics as structured data

```nieve
struct Diagnostic {
    code: DiagnosticCode,
    severity: Severity,
    message: String,
    labels: List<DiagnosticLabel>,
    notes: List<String>,
    help: List<String>,
    fixes: List<DiagnosticFix>,
    related: List<Diagnostic>,
}
struct SourceSpan {
    source: SourceId,
    start: Int,
    length: Int,
}
struct DiagnosticLabel {
    span: SourceSpan,
    message: String,
    kind: LabelKind,
}
```

Stable source identities and revision information are necessary for correct spans and
machine-applicable edits. Choose internal offset units and explicit conversions for LSP position
encodings. Multiple sources, Unicode, escaped typed literals and generated resources require source
mappings. Diagnostic codes should be namespaced and stable; severity policy is a separate concern
from the underlying error classification.

```nieve
#[diagnostic::code("config.invalid_port")]
#[diagnostic::severity(.Error)]
error InvalidPort {
    value: Int,
    span: SourceSpan,
}
```

These attributes are new proposals, not existing core attributes. They could materialize typed
metadata or generate validated protocol implementations if the compile-time contracts permit that.
For dynamic diagnostics:

```nieve
impl DiagnosticProvider for InvalidPort {
    function diagnostic(self) -> Diagnostic {
        Diagnostic(
            code: "config.invalid_port",
            severity: .Error,
            message: "Invalid server port",
            labels: [DiagnosticLabel(
                span: self.span,
                message: "Expected a port between 0 and 65535",
                kind: .Primary,
            )],
            help: ["Choose a valid TCP port"],
            // Remaining fields omitted in this illustrative constructor.
        )
    }
}
```

One possible rendered projection:

```text
error[config.invalid_port]: Invalid server port
  --> server.toml:3:8
   |
 3 | port = 99999
   |        ^^^^^ expected a value between 0 and 65535
   |
   = help: Choose a valid TCP port.
   = context: Initializing server → Loading configuration
```

The same data can feed terminal rendering, LSP diagnostics and code actions, structured JSON, build
output and host application consoles. Compiler errors, lint rules, runtime reports, typed literal
errors, loaders and compile-time validation should share a schema where practical. Do not assume an
arbitrary diagnostic attribute can grant runtime behavior: `attributes.md` requires validated
materialized contracts.

Generating diagnostic data is separate from rendering or emitting it. A guest does not need terminal
access merely to report an error. Hosts can select source excerpts, redaction, output formats and
retention policies. Machine-applicable fixes need source revision checks and explicit applicability
metadata; not all help text is a safe automatic fix.

## 11. Execution outcomes: Exit and Cause (preferred concept)

```nieve
enum Exit<T, E> {
    Success(T),
    Failure(Cause<E>),
}
enum Cause<E> {
    Fail(Report<E>),
    Defect(DefectInfo),
    Cancelled(Cancellation),
    Sequential(Cause<E>, Cause<E>),
    Parallel(Cause<E>, Cause<E>),
}
```

A conceptual recursive sum type: actual representation needs indirection or another finite-size
structure. `Fail(Report<E>)` reflects the latest report-aware proposal, not a finalized type.
Effect's Cause/Exit inspire the separation between ordinary typed errors and broader execution
outcomes, and between sequential and parallel failures. Do not assume arbitrary runtime defects are
recoverable or that a VM can continue after corruption.

Example: a query fails, then rollback fails. The final cause preserves both in order. Parallel child
failures may instead be combined as `Parallel`. Cancellation is not a successful result and should
not be swallowed by normal try. A boundary may observe cancellation after the relevant structured
scope has completed its cleanup.

```nieve
let outcome = exit {
    scoped {
        let tx = using(database().begin_transaction());
        tx.execute(query)
    }
};
```

`exit` is a candidate outcome observer; this could be a library/runtime boundary rather than a
keyword. Clarify which defects can be observed, how child cancellation propagates, how multiple
causes are ordered and whether `Exit` is exposed to routine business logic or primarily execution
boundaries.

## 12. Contextual resource finalization (preferred)

The current direction is contextual defer, not lexical defer. `defer { ... }` registers cleanup in
the active resource_scope. `using` safely coordinates acquisition and registration; its overloads
accept standardized finalize, custom release, or an outcome-aware release. `scoped` creates a
managed lifetime and installs the resource scope via provide(Context). It closes the lifetime on
exit. Finalizers may suspend or fail; their effects become observable at scope completion. See
resources.md for preferred APIs and lifecycle constraints.

```text
function read_config(_ path: Path) -> Buffer {
    scoped {
        let file = using(filesystem().open(path));
        file.read()
    }
}

// Inferred:
// suspend function read_config(_ path: Path) -> Buffer
// throws OpenError | ReadError | CloseError
// requires filesystem;
```

An outer try_report can observe expected errors at completion; a handler around acquisition cannot
catch a later cleanup error. Preserve both body and cleanup failures in Cause, ordered sequentially
where appropriate. Cancellation does not guarantee reversal of host side effects. Ownership and
escape checks, shutdown phases, and compound-error handling remain unresolved. The following
external-language inspiration examples are retained for comparison.

### Inspiration examples

Zig lexical cleanup:

```zig
const file = try openFile();
defer file.close();
errdefer rollback();
```

Go function-scoped cleanup:

```go
f, err := os.Open(path)
if err != nil { return err }
defer f.Close()
```

Rust deterministic destruction (synchronous Drop, not async finalization):

```rust
impl Drop for Guard {
    fn drop(&mut self) { self.release(); }
}
```

Python context managers, including asynchronous entry and exit:

```python
with open(path) as f:
    data = f.read()

async with pool.acquire() as connection:
    await connection.execute(query)
```

JavaScript explicit resource management:

```javascript
using resource = acquire();
// In an async context:
await using connection = await acquireConnection();
```

Lua to-be-closed variables:

```lua
local file <close> = assert(io.open(path))
```

Effect protected acquisition and release:

```typescript
const resource = Effect.acquireRelease(acquire, release);
const program = Effect.scoped(Effect.flatMap(resource, use));
```

Take explicit lifetime registration, managed contexts and async cleanup. Do not bind deterministic
release to an undecided memory model or require a distinct keyword for every exit case. Rust
destructor behavior is not a substitute for async resource scopes. Exact recent Rust guard APIs were
not verified for this draft and are not relied upon.

## 13. Contextual requirements and host authority

Requirements are named declaration identities, not types. Access via `filesystem()` or `logger()`;
inferred requirements are transitive. `Context<R>` contains materialized values, and
`provide(context)` overlays them for a computation. Optional lookup does not require presence. See
requirements.md, context.md, effects.md and capabilities.md. No context binding grants native
authority: Rust validates host operation requests, owns native resources, and supplies encoded
responses. Runtime and compile-time authority are separate. Computational effects are distinct from
materialized attribute effects.

## 14. Host integration and VM outcomes

The existing architecture uses Rust and FuseVM as the intended execution foundation; none of the
following APIs claim to exist in FuseVM. Static callable descriptors should expose error identities,
successful output type, requirements and suspension without running arbitrary callbacks.

```rust
// Illustrative Nieve-facing API.
let exit = runtime.invoke("app::initialize", args).await?;
match exit {
    Exit::Success(value) => consume(value),
    Exit::Failure(cause) => host_diagnostics.emit_cause(cause),
}
```

The outer Rust `?` conceptually represents infrastructure errors, separate from a valid guest
execution's outcome. An explicit guest Result returned as data may produce
`Exit::Success(Value::Result(Err(...)))`; an uncaught guest throw instead produces
`Exit::Failure(Cause::Fail(...))`.

A paused execution is not an exit. Monty's externally mediated execution motivates considering a
step/resume interface:

```rust
enum ExecutionState {
    Completed(Exit<Value, GuestError>),
    Suspended {
        continuation: Continuation,
        request: HostRequest,
    },
}
```

This is a conceptual state model, not Monty's or FuseVM's exact API. Multiple host requests,
cancellation, continuation ownership and reentrancy need explicit design. Hard host termination may
prevent guest cleanup; host-owned handles must have independent release mechanisms. Runtime quotas
must constrain report data, trace retention and cleanup work. Source references and attachments must
not leak privileged host data.

## 15. Responsibility split

| Layer | Preferred responsibility |
| --- | --- |
| Language | Typed throws, propagation, intrinsic failure handlers, effect inference, source identity |
| Core/runtime | Option, Result, Exit, Cause, error occurrences, scope/finalization substrate |
| Standard library | Report APIs, diagnostic schema/builders, context helpers, typed attachments |
| Tooling | Inlay hints, terminal/LSP/JSON projections, fix applicability |
| Host | Capabilities, execution policy, cancellation, redaction, resource fallback |

The boundary between core and std for Report/Diagnostic remains open. The important commitment is a
shared standardized contract available to the compiler, analyzer, guest and host rather than
unrelated third-party conventions.

## 16. Open decisions and integration checklist

- No universal null/undefined is favored; decide shorthand, host optional mappings, unit and
  missing-field semantics.
- Specify typed error declarations, error unions, inference, explicit infallibility and API
  compatibility.
- Decide compound-error handling in try and try_report; preserve aggregate causes, report
  information and rethrow context.
- Specify deferred/trailing closure handling, block exit rules and whether typed catch syntax is
  needed in addition to match/try.
- Define generic error/capability/suspension polymorphism, inference across modules and callable
  subtyping.
- Separate runtime effects from compile-time attribute effects and enforce phase-specific authority.
- Define diagnostic source identity, span encodings, metadata schemas, typed attachments and
  reporting cost policies.
- Specify cancellation, resource registration, managed scope, cleanup failure aggregation, async
  cleanup and structured concurrency before claiming guarantees.
- Update historical examples in `attributes.md`, `typed_literals.md`, `embedding.md` and other
  sources only after the relevant decisions settle. The existing `Result<Self, LiteralDiagnostic>`
  contract can remain an explicit data result.

This revision supersedes earlier capture and lexical-defer proposals; external-language inspiration
examples remain historical comparisons.

## References and further reading

- [Tony Hoare: Null References, The Billion Dollar Mistake](https://www.infoq.com/presentations/Null-References-The-Billion-Dollar-Mistake-Tony-Hoare/)
- [Rust Option](https://doc.rust-lang.org/std/option/),
  [Result](https://doc.rust-lang.org/std/result/),
  [Drop](https://doc.rust-lang.org/std/ops/trait.Drop.html)
- [Kotlin null safety](https://kotlinlang.org/docs/null-safety.html),
  [context parameters](https://kotlinlang.org/docs/context-parameters.html),
  [KEEP repository](https://github.com/Kotlin/KEEP),
  [Rich Errors design discussion](https://github.com/Kotlin/KEEP/discussions/487),
  [KEEP-0441 motivation](https://github.com/Kotlin/KEEP/blob/main/proposals/KEEP-0441-rich-errors-motivation.md)
- [Arrow typed errors](https://arrow-kt.io/learn/typed-errors/)
- [Zig language reference](https://ziglang.org/documentation/master/)
- [Swift typed throws SE-0413](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0413-typed-throws.md)
- [Effect documentation](https://effect.website/docs/),
  [Effect repository](https://github.com/Effect-TS/effect)
- [thiserror](https://docs.rs/thiserror/), [anyhow](https://docs.rs/anyhow/),
  [error-stack](https://docs.rs/error-stack/), [Miette](https://docs.rs/miette/)
- [Python contextlib](https://docs.python.org/3/library/contextlib.html),
  [JavaScript resource management proposal](https://github.com/tc39/proposal-explicit-resource-management),
  [Lua 5.4 reference](https://www.lua.org/manual/5.4/manual.html),
  [Go defer](https://go.dev/ref/spec#Defer_statements)
- [Monty](https://github.com/pydantic/monty),
  [Koka](https://koka-lang.github.io/koka/doc/index.html)

Reference links and native-language examples are collected from the design discussions and general
language knowledge; they have not been freshly verified or compiled for this artifact. Proposal
links and version-dependent syntax should be checked when turning this working design into a formal
specification.
