# Inspirations

Nieve draws inspiration from existing programming languages, runtimes, compilers, analyzers, and
developer tools.

These projects are studied for their design decisions, implementation strategies, architectural
patterns, and developer experience. They are not necessarily dependencies, nor does their inclusion
imply that Nieve intends to reproduce their behavior.

## Language design

### Rust

- Expression-oriented language design.
- Immutable bindings by default and explicit mutability.
- Traits, associated types, generics, and trait implementations.
- Algebraic data types and pattern matching.
- Structured error handling through `Option` and `Result`.
- Attributes and conditional compilation.
- Visibility, modules, packages, and workspaces.
- Standard library organization and API design.
- Integrated build, test, formatting, and analysis tooling.
- Language evolution through a structured RFC process.

#### JavaScript

- First-class functions and closures.
- Object, array, and collection literals.
- Destructuring, rest, and spread expressions.
- Template literals and string interpolation.
- Iterators, generators, and asynchronous execution.
- Typed arrays, array buffers, and binary data manipulation.
- Dynamic module loading.
- Runtime interoperability and embedding.
- Separation between language specification, runtime, and host-provided capabilities.

#### TypeScript

- Structural type systems.
- Type inference and contextual typing.
- Union, intersection, and literal types.
- Generic constraints and conditional types.
- Control-flow analysis and type narrowing.
- Discriminated unions.
- Compile-time representation of dynamic runtime behavior.
- Symbol resolution and semantic analysis.
- Language services and incremental project analysis.
- Structured concurrency ala Effect fibers, error as values and dependency injection

#### Kotlin

- Nullability as part of the type system.
- Extension functions and properties.
- Named and default arguments.
- Data classes and sealed hierarchies.
- Smart casts and control-flow-based type refinement.
- Scope functions and receiver-based lambdas.
- Implicit lambda parameters.
- Delegated properties.
- Operator conventions.
- Concise declarations and expression-oriented constructs.
- Multiplatform language and standard library design.
- Structured concurrency via kotlinx.coroutines

#### Lua

- Embeddability as a foundational language property.
- Lightweight runtime instances.
- Host-defined functions and native modules.
- Explicit host/runtime value exchange.
- Tables and collection construction.
- Metatables and metamethods.
- Closures and lexical scoping.
- Coroutines and cooperative execution.
- Multiple return values.
- Programmable module loading.
- Garbage collection and runtime lifecycle management.
- A compact language core with a relatively small standard library.

#### Python

- Readable and expressive language constructs.
- Positional-only and keyword-only parameters.
- Default arguments and variadic parameters.
- Collection comprehensions.
- Destructuring and iterable protocols.
- Generators and asynchronous iteration.
- Decorators and structured declaration metadata.
- Runtime introspection.
- Special methods and language-level protocols.
- Gradual typing and type annotations.
- A comprehensive standard library.
- Language evolution through Python Enhancement Proposals (PEPs).

#### PHP

- Attributes and structured declaration metadata.
- Runtime reflection APIs.
- Named arguments.
- Constructor property promotion.
- Interfaces, traits, and trait composition.
- Enumerations and backed enumerations.
- Union and intersection types.
- Namespace organization.
- Magic methods and object behavior.
- Closures and first-class callable expressions.
- Native extensions and host-provided functionality.
- Public language evolution through RFCs.

#### Swift

- External argument labels and internal parameter names.
- Explicit omission of argument labels.
- Positional, labeled, default, and variadic arguments.
- Function signatures that communicate intent at the call site.
- Function and initializer overloading.
- Trailing closures and multiple trailing closures.
- Designated, convenience, memberwise, and failable initializers.
- Array, dictionary, and set initialization.
- Collection construction from sequences.
- Type-directed collection literals.
- Protocol-based literal initialization through `ExpressibleByArrayLiteral` and
  `ExpressibleByDictionaryLiteral`.
- Protocols and protocol extensions.
- Associated types and generic constraints.
- Value semantics and copy-on-write collections.
- Result builders and structured declarative APIs.
- Standard library protocols for sequences, collections, and iterators.
- Language evolution through the Swift Evolution process.

### Implementation and runtime

#### Menke Technologies

The Menke Technologies ecosystem serves as a reference for studying language implementation in Rust,
shared execution infrastructure, and the organization of cooperating language frontends and
runtimes.

##### Strykelang

- Lexer and parser implementation.
- Dynamic language semantics.
- AST representation and lowering.
- Bytecode compilation.
- Runtime value representation.
- Built-in functions and native functionality.
- Interpreter and JIT integration.
- Language compatibility strategies.
- Organization of a general-purpose language implementation.

##### Zshrs

- Implementation of a mature language in Rust.
- Shell grammar and parsing.
- Language compatibility and behavioral testing.
- Bytecode compilation of shell constructs.
- Runtime state and execution contexts.
- Native plugin architecture.
- Persistent execution infrastructure.
- Integration with a shared virtual machine.

##### FuseVM

- Language-independent execution infrastructure.
- Shared bytecode instruction sets.
- Separation of language frontends from execution engines.
- Operand and runtime value representation.
- Virtual machine dispatch.
- Call frames and execution state.
- Fused instructions and superinstructions.
- Tiered execution and JIT compilation.
- Cranelift integration.
- Profiling and runtime optimization.
- Supporting multiple language frontends through a common execution model.

#### Pydantic Monty

Monty serves as a reference for implementing a lightweight, embeddable, and sandboxed interpreter in
Rust, with particular emphasis on executing untrusted code within host applications.

Areas of interest:

- Lightweight interpreter architecture.
- Sandboxed execution and runtime isolation.
- Explicit host-controlled capabilities.
- External function registration and invocation.
- Host/runtime value conversion.
- Execution suspension and resumption.
- Serialization of execution state.
- Asynchronous host function integration.
- Runtime resource accounting.
- Memory, execution time, and recursion limits.
- Interpreter lifecycle management.
- Separation between language execution and external side effects.
- Restricted standard library design.
- Predictable execution of untrusted code.
- Rust-based implementation and host language bindings.
- Performance and interpreter startup costs.

Monty is particularly relevant to Nieve's embedding architecture, where the host application should
retain control over the capabilities, resources, and external functionality available to embedded
programs.

Its restricted Python execution model is studied as an architectural reference rather than a
restriction on Nieve's intended language semantics.

### Analysis and developer tooling

#### TypeScript Go

The native TypeScript compiler implementation serves as a reference for building a large-scale
semantic analysis and language service infrastructure.

Areas of interest:

- Lexer, parser, and syntax tree representation.
- Binding and symbol tables.
- Scope construction and name resolution.
- Type checking and type inference.
- Control-flow analysis.
- Compiler diagnostics.
- Incremental analysis.
- Project and workspace modeling.
- Language server architecture.
- Performance and memory efficiency.
- Compatibility testing across compiler implementations.

#### Mago

Mago serves as a reference for implementing an integrated language toolchain in Rust for PHP.

Areas of interest:

- Lexer and parser architecture.
- AST representation.
- Symbol discovery and indexing.
- Semantic analysis.
- Type inference and type narrowing.
- Control-flow analysis.
- Reflection-informed analysis.
- Diagnostic reporting.
- Lint rule architecture.
- Formatting and automated fixes.
- Project configuration and dependency discovery.
- Shared infrastructure between analysis and formatting tools.

#### EmmyLua

In particular, the Rust implementation of the EmmyLua analyzer serves as a reference for providing
rich static tooling for a dynamic programming language.

Areas of interest:

- Syntax tree representation.
- Incremental parsing and analysis.
- Semantic indexing.
- Annotation-based type systems.
- Type inference for dynamic languages.
- Module and dependency resolution.
- Workspace-wide symbol analysis.
- Type information for host-provided APIs.
- Language server integration.
- Completion, navigation, references, and rename operations.
- Documentation-driven semantic analysis.

#### Biome

Biome serves as a reference for developing an integrated, convention-oriented developer toolchain.

Areas of interest:

- Lossless concrete syntax trees.
- Rowan-inspired syntax infrastructure.
- Error-tolerant parsing.
- Generated syntax node definitions.
- Typed syntax tree interfaces.
- Semantic models.
- Formatter architecture.
- Comment preservation.
- Lint rule organization.
- Diagnostic infrastructure.
- Automated code transformations.
- Workspace services.
- Unified CLI and editor integration.
- Performance-oriented Rust implementation.

#### Oxc

The Oxc ecosystem serves as a reference for performance-oriented JavaScript and TypeScript language
infrastructure implemented in Rust.

Areas of interest:

- High-performance lexical analysis and parsing.
- Arena allocation.
- AST representation.
- Generated AST traversal infrastructure.
- Semantic analysis and symbol resolution.
- Scope representation.
- Control-flow graphs.
- Source spans and diagnostic reporting.
- Code generation and transformations.
- Shared infrastructure across specialized developer tools.

##### Oxlint

- Lint rule infrastructure.
- Syntax-aware and semantic linting.
- Type-aware linting.
- Diagnostic precision.
- Automated fixes.
- Rule configuration and categories.
- Parallel analysis and performance.

##### Oxfmt

- AST-aware formatting.
- Consistent formatting conventions.
- Comment and whitespace handling.
- Formatting performance.
- Compatibility with established formatting conventions.
- Integration with shared language infrastructure.

#### Tree-sitter

Tree-sitter serves as a reference for incremental parsing and editor-oriented syntax infrastructure.

Areas of interest:

- Declarative grammar definitions.
- Incremental concrete syntax trees.
- Error recovery and incomplete source code.
- Syntax queries.
- Syntax highlighting.
- Language injections.
- Structural source navigation.
- Editor integration.
- Grammar testing.

Tree-sitter is studied as syntax infrastructure rather than as a replacement for Nieve's semantic
analyzer.

### Technical references

This section maintains a curated index of specifications, documentation, language evolution
processes, implementation repositories, and related technical resources.

Version information is a reference snapshot dated **2026-11-28**. Versions identify the stable state
of the referenced ecosystem when reviewed, rather than compatibility targets or dependency
requirements.

#### Language version snapshot

| Language | Stable version | Release information |
| --- | --- | --- |
| Rust | 1.100.1 | [Release notes](https://doc.rust-lang.org/releases.html) |
| JavaScript | ECMAScript 2026 (ES17) | [ECMA-262](https://ecma-international.org/publications-and-standards/standards/ecma-262/) |
| TypeScript | 7.0.2 | [Releases](https://github.com/microsoft/TypeScript/releases) |
| Kotlin | 2.4.21 | [Release history](https://kotlinlang.org/docs/releases.html) |
| Lua | 5.5.1 | [Version history](https://www.lua.org/versions.html) |
| Python | 3.15.2 | [Releases](https://www.python.org/downloads/) |
| PHP | 8.6.0 | [Changelog](https://www.php.net/ChangeLog-8.php) |
| Swift | 6.4.3 | [Install and releases](https://www.swift.org/install/) |

#### Rust references

**Language and standard library**:

- [Official website](https://rust-lang.org/)
- [The Rust Reference](https://doc.rust-lang.org/reference/)
- [The Rust Programming Language](https://doc.rust-lang.org/book/)
- [Standard library documentation](https://doc.rust-lang.org/std/)
- [The Rustonomicon](https://doc.rust-lang.org/nomicon/)
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [The Cargo Book](https://doc.rust-lang.org/cargo/)
- [The Edition Guide](https://doc.rust-lang.org/edition-guide/)

**Language evolution**:

- [Rust RFCs](https://rust-lang.github.io/rfcs/)
- [RFC repository](https://github.com/rust-lang/rfcs)
- [Rust Internals](https://internals.rust-lang.org/)
- [Rust project goals](https://rust-lang.github.io/rust-project-goals/)

**Implementation**:

- [Compiler and standard library](https://github.com/rust-lang/rust)
- [Rust Compiler Development Guide](https://rustc-dev-guide.rust-lang.org/)
- [Cargo](https://github.com/rust-lang/cargo)
- [Rust Analyzer](https://github.com/rust-lang/rust-analyzer)
- [Rustfmt](https://github.com/rust-lang/rustfmt)
- [Clippy](https://github.com/rust-lang/rust-clippy)

#### JavaScript references

**Language and built-in APIs**:

- [ECMAScript specification](https://tc39.es/ecma262/)
- [Published ECMAScript standards](https://ecma-international.org/publications-and-standards/standards/ecma-262/)
- [MDN JavaScript reference](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference)
- [Standard built-in objects](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects)
- [JavaScript language guide](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Guide)

**Language evolution**:

- [TC39](https://tc39.es/)
- [Proposal repository](https://github.com/tc39/proposals)
- [TC39 proposal process](https://tc39.es/process-document/)
- [TC39 Discourse](https://es.discourse.group/)
- [TC39 meeting notes](https://github.com/tc39/notes)

**Implementation and runtime**:

- [ECMAScript specification source](https://github.com/tc39/ecma262)
- [Test262 conformance suite](https://github.com/tc39/test262)
- [V8](https://github.com/v8/v8)
- [V8 embedding guide](https://v8.dev/docs/embed)
- [SpiderMonkey](https://spidermonkey.dev/)
- [QuickJS](https://bellard.org/quickjs/)
- [QuickJS-NG](https://github.com/quickjs-ng/quickjs)
- [Node.js](https://github.com/nodejs/node)
- [Deno](https://github.com/denoland/deno)

#### TypeScript references

**Language and standard library**:

- [Official website](https://www.typescriptlang.org/)
- [TypeScript Handbook](https://www.typescriptlang.org/docs/handbook/intro.html)
- [TypeScript grammar and implementation](https://github.com/microsoft/TypeScript)
- [Utility types](https://www.typescriptlang.org/docs/handbook/utility-types.html)
- [Standard library declarations](https://github.com/microsoft/TypeScript/tree/main/src/lib)
- [TSConfig reference](https://www.typescriptlang.org/tsconfig/)
- [Release notes](https://www.typescriptlang.org/docs/handbook/release-notes/overview.html)

**Language evolution**:

- [Design goals](https://github.com/microsoft/TypeScript/wiki/TypeScript-Design-Goals)
- [Design meeting notes](https://github.com/microsoft/TypeScript/issues?q=label%3A%22Design+Notes%22)
- [Language suggestions and issues](https://github.com/microsoft/TypeScript/issues)
- [Roadmap](https://github.com/microsoft/TypeScript/wiki/Roadmap)

**Implementation**:

- [Original TypeScript compiler](https://github.com/microsoft/TypeScript)
- [Native TypeScript compiler](https://github.com/microsoft/typescript-go)
- [TypeScript compiler architecture](https://github.com/microsoft/TypeScript/wiki/Architectural-Overview)
- [Compiler API](https://github.com/microsoft/TypeScript/wiki/Using-the-Compiler-API)

#### Kotlin references

**Language and standard library**:

- [Official website](https://kotlinlang.org/)
- [Language documentation](https://kotlinlang.org/docs/home.html)
- [Language specification](https://kotlinlang.org/spec/)
- [Grammar](https://kotlinlang.org/docs/reference/grammar.html)
- [Standard library API](https://kotlinlang.org/api/core/kotlin-stdlib/)
- [Coding conventions](https://kotlinlang.org/docs/coding-conventions.html)
- [Release history](https://kotlinlang.org/docs/releases.html)

**Language evolution**:

- [Kotlin Evolution and Enhancement Process (KEEP)](https://github.com/Kotlin/KEEP)
- [Kotlin language evolution](https://kotlinlang.org/docs/kotlin-evolution-principles.html)
- [Kotlin Discussions](https://discuss.kotlinlang.org/)
- [Kotlin issue tracker](https://youtrack.jetbrains.com/issues/KT)

**Implementation**:

- [Compiler and standard library](https://github.com/JetBrains/kotlin)
- [Kotlin Analysis API](https://github.com/JetBrains/kotlin/tree/master/analysis)
- [Kotlin Coroutines](https://github.com/Kotlin/kotlinx.coroutines)
- [Kotlin Serialization](https://github.com/Kotlin/kotlinx.serialization)

#### Lua references

**Language and standard library**:

- [Official website](https://www.lua.org/)
- [Lua 5.5 reference manual](https://www.lua.org/manual/5.5/)
- [Standard libraries](https://www.lua.org/manual/5.5/manual.html#6)
- [Lua C API](https://www.lua.org/manual/5.5/manual.html#4)
- [Programming in Lua](https://www.lua.org/pil/)
- [Version history](https://www.lua.org/versions.html)
- [Download archive](https://www.lua.org/ftp/)

**Language evolution**:

- [Lua mailing list](https://www.lua.org/lua-l.html)
- [Work area and development releases](https://www.lua.org/work/)
- [Lua community wiki](https://lua-users.org/wiki/)

**Implementation and embedding**:

- [Lua source repository](https://github.com/lua/lua)
- [Official source browser](https://www.lua.org/source/)
- [LuaJIT](https://github.com/LuaJIT/LuaJIT)
- [mlua — Rust bindings for Lua](https://github.com/mlua-rs/mlua)
- [Luau](https://github.com/luau-lang/luau)
- [Luau RFCs](https://rfcs.luau.org/)
- [Luau documentation](https://luau.org/)

Luau is an additional reference for exploring static typing, analysis, and sandboxing in a
Lua-derived language.

#### Python references

**Language and standard library**:

- [Official website](https://www.python.org/)
- [Language reference](https://docs.python.org/3/reference/)
- [Standard library](https://docs.python.org/3/library/)
- [Python data model](https://docs.python.org/3/reference/datamodel.html)
- [Typing specification](https://typing.python.org/en/latest/spec/)
- [Python C API](https://docs.python.org/3/c-api/)
- [Extending and embedding Python](https://docs.python.org/3/extending/)

**Language evolution**:

- [Python Enhancement Proposals (PEPs)](https://peps.python.org/)
- [PEP repository](https://github.com/python/peps)
- [Python Discourse](https://discuss.python.org/)
- [Python Developer's Guide](https://devguide.python.org/)

**Implementation and tooling**:

- [CPython](https://github.com/python/cpython)
- [CPython internals](https://devguide.python.org/internals/)
- [RustPython](https://github.com/RustPython/RustPython)
- [PyO3](https://github.com/PyO3/pyo3)
- [Pyright](https://github.com/microsoft/pyright)
- [Ruff](https://github.com/astral-sh/ruff)

#### PHP references

**Language and standard library**:

- [Official website](https://www.php.net/)
- [PHP manual](https://www.php.net/manual/en/)
- [Language reference](https://www.php.net/manual/en/langref.php)
- [Function reference](https://www.php.net/manual/en/funcref.php)
- [Attributes](https://www.php.net/manual/en/language.attributes.php)
- [Reflection](https://www.php.net/manual/en/book.reflection.php)
- [Type system](https://www.php.net/manual/en/language.types.type-system.php)
- [Release changelog](https://www.php.net/ChangeLog-8.php)

**Language evolution**:

- [PHP RFC index](https://wiki.php.net/rfc)
- [RFC process](https://wiki.php.net/rfc/howto)
- [PHP Internals mailing list archive](https://externals.io/)
- [PHP mailing lists](https://www.php.net/mailing-lists.php)

**Implementation and tooling**:

- [PHP source and Zend Engine](https://github.com/php/php-src)
- [PHP Internals Book](https://www.phpinternalsbook.com/)
- [PHP documentation source](https://github.com/php/doc-en)
- [PHP Parser](https://github.com/nikic/PHP-Parser)
- [PHPStan](https://github.com/phpstan/phpstan)
- [Psalm](https://github.com/vimeo/psalm)

#### Swift references

**Language and standard library**:

- [Official website](https://www.swift.org/)
- [The Swift Programming Language](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/)
- [Language reference](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/aboutthelanguagereference/)
- [Standard library documentation](https://developer.apple.com/documentation/swift)
- [API Design Guidelines](https://www.swift.org/documentation/api-design-guidelines/)

**Calling conventions and initialization**:

- [Functions and argument labels](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/functions/)
- [Closures](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/closures/)
- [Initialization](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/initialization/)
- [Collection types](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/collectiontypes/)
- [Protocols](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/protocols/)
- [Generics](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/generics/)
- [ExpressibleByArrayLiteral](https://developer.apple.com/documentation/swift/expressiblebyarrayliteral)
- [ExpressibleByDictionaryLiteral](https://developer.apple.com/documentation/swift/expressiblebydictionaryliteral)
- [Sequence](https://developer.apple.com/documentation/swift/sequence)
- [Collection](https://developer.apple.com/documentation/swift/collection)

**Language evolution**:

- [Swift Evolution](https://www.swift.org/swift-evolution/)
- [Evolution proposal repository](https://github.com/swiftlang/swift-evolution)
- [Swift Forums](https://forums.swift.org/)
- [Evolution discussions](https://forums.swift.org/c/evolution/5)
- [SE-0046 — First parameter labels](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0046-first-label.md)
- [SE-0279 — Multiple trailing closures](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0279-multiple-trailing-closures.md)
- [SE-0289 — Result builders](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0289-result-builders.md)

**Implementation and tooling**:

- [Compiler and standard library](https://github.com/swiftlang/swift)
- [Swift Syntax](https://github.com/swiftlang/swift-syntax)
- [Swift Collections](https://github.com/apple/swift-collections)
- [Swift Algorithms](https://github.com/apple/swift-algorithms)
- [Swift Package Manager](https://github.com/swiftlang/swift-package-manager)
- [SourceKit-LSP](https://github.com/swiftlang/sourcekit-lsp)
- [Swift Format](https://github.com/swiftlang/swift-format)

#### Menke Technologies references

**Organization**:

- [GitHub organization](https://github.com/MenkeTechnologies)
- [Project documentation index](https://menketechnologies.github.io/projects.html)
- [Umbrella workspace](https://github.com/MenkeTechnologies/MenkeTechnologiesMeta)

**Strykelang**:

- [Source repository](https://github.com/MenkeTechnologies/strykelang)
- [Documentation](https://menketechnologies.github.io/strykelang/)
- [Issues](https://github.com/MenkeTechnologies/strykelang/issues)
- [Releases](https://github.com/MenkeTechnologies/strykelang/releases)

**Zshrs**:

- [Source repository](https://github.com/MenkeTechnologies/zshrs)
- [Documentation](https://menketechnologies.github.io/zshrs/)
- [Issues](https://github.com/MenkeTechnologies/zshrs/issues)
- [Releases](https://github.com/MenkeTechnologies/zshrs/releases)

**FuseVM**:

- [Source repository](https://github.com/MenkeTechnologies/fusevm)
- [Documentation](https://menketechnologies.github.io/fusevm/)
- [Issues](https://github.com/MenkeTechnologies/fusevm/issues)
- [Releases](https://github.com/MenkeTechnologies/fusevm/releases)

#### Pydantic Monty references

- [Pydantic GitHub organization](https://github.com/pydantic)
- [Monty source repository](https://github.com/pydantic/monty)
- [README and usage documentation](https://github.com/pydantic/monty#readme)
- [Issues](https://github.com/pydantic/monty/issues)
- [Pull requests](https://github.com/pydantic/monty/pulls)
- [Releases](https://github.com/pydantic/monty/releases)
- [Python package](https://pypi.org/project/pydantic-monty/)

#### TypeScript Go references

- [Source repository](https://github.com/microsoft/typescript-go)
- [Issues](https://github.com/microsoft/typescript-go/issues)
- [Discussions](https://github.com/microsoft/typescript-go/discussions)
- [Releases](https://github.com/microsoft/typescript-go/releases)
- [TypeScript development blog](https://devblogs.microsoft.com/typescript/)

#### Mago references

- [Official website and documentation](https://mago.carthage.software/)
- [Source repository](https://github.com/carthage-software/mago)
- [Rust workspace and implementation crates](https://github.com/carthage-software/mago/tree/main/crates)
- [Issues](https://github.com/carthage-software/mago/issues)
- [Discussions](https://github.com/carthage-software/mago/discussions)
- [Releases](https://github.com/carthage-software/mago/releases)

#### EmmyLua references

- [GitHub organization](https://github.com/EmmyLuaLS)
- [Rust analyzer](https://github.com/EmmyLuaLS/emmylua-analyzer-rust)
- [Analyzer issues](https://github.com/EmmyLuaLS/emmylua-analyzer-rust/issues)
- [Analyzer releases](https://github.com/EmmyLuaLS/emmylua-analyzer-rust/releases)
- [Lua Language Server](https://github.com/LuaLS/lua-language-server)
- [Lua Language Server documentation](https://luals.github.io/)

#### Biome references

- [Official website](https://biomejs.dev/)
- [Documentation](https://biomejs.dev/guides/getting-started/)
- [Internals](https://biomejs.dev/internals/)
- [Architecture](https://biomejs.dev/internals/architecture/)
- [Formatter](https://biomejs.dev/formatter/)
- [Linter](https://biomejs.dev/linter/)
- [Source repository](https://github.com/biomejs/biome)
- [Implementation crates](https://github.com/biomejs/biome/tree/main/crates)
- [Issues](https://github.com/biomejs/biome/issues)
- [Discussions](https://github.com/biomejs/biome/discussions)
- [Releases](https://github.com/biomejs/biome/releases)
- [Rowan syntax tree library](https://github.com/rust-analyzer/rowan)

#### Oxc, Oxlint, and Oxfmt references

- [Official website](https://oxc.rs/)
- [Documentation](https://oxc.rs/docs/guide/)
- [GitHub organization](https://github.com/oxc-project)
- [Oxc source repository](https://github.com/oxc-project/oxc)
- [Implementation crates](https://github.com/oxc-project/oxc/tree/main/crates)
- [Parser crate](https://docs.rs/oxc_parser/)
- [AST crate](https://docs.rs/oxc_ast/)
- [Allocator crate](https://docs.rs/oxc_allocator/)
- [Semantic analysis crate](https://docs.rs/oxc_semantic/)
- [Oxlint documentation](https://oxc.rs/docs/guide/usage/linter.html)
- [Oxfmt documentation](https://oxc.rs/docs/guide/usage/formatter.html)
- [Issues](https://github.com/oxc-project/oxc/issues)
- [Discussions](https://github.com/oxc-project/oxc/discussions)
- [Releases](https://github.com/oxc-project/oxc/releases)

#### Tree-sitter references

- [Official documentation](https://tree-sitter.github.io/tree-sitter/)
- [Grammar development documentation](https://tree-sitter.github.io/tree-sitter/creating-parsers/)
- [Query syntax](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/)
- [Source repository](https://github.com/tree-sitter/tree-sitter)
- [GitHub organization](https://github.com/tree-sitter)
- [Issues](https://github.com/tree-sitter/tree-sitter/issues)
- [Discussions](https://github.com/tree-sitter/tree-sitter/discussions)
- [Releases](https://github.com/tree-sitter/tree-sitter/releases)

### Supporting technical references

The following projects and specifications are relevant to implementing Nieve but are not necessarily
direct influences on its language semantics.

| Project | Area of interest | References |
| --- | --- | --- |
| Language Server Protocol | Editor interoperability | [Specification](https://microsoft.github.io/language-server-protocol/) · [Repository](https://github.com/microsoft/language-server-protocol) |
| Debug Adapter Protocol | Debugger interoperability | [Specification](https://microsoft.github.io/debug-adapter-protocol/) · [Repository](https://github.com/microsoft/debug-adapter-protocol) |
| Cranelift | Native code generation and JIT compilation | [Project](https://cranelift.dev/) · [Repository](https://github.com/bytecodealliance/wasmtime) |
| LLVM | Intermediate representations and native compilation | [Documentation](https://llvm.org/docs/) · [Repository](https://github.com/llvm/llvm-project) |
| WebAssembly | Portable execution and sandboxing | [Specification](https://webassembly.github.io/spec/) · [Repository](https://github.com/WebAssembly/spec) |
| Salsa | Incremental computation and semantic analysis | [Documentation](https://salsa-rs.github.io/salsa/) · [Repository](https://github.com/salsa-rs/salsa) |
| Rowan | Lossless syntax trees | [API](https://docs.rs/rowan/) · [Repository](https://github.com/rust-analyzer/rowan) |
| Logos | Lexer generation in Rust | [Documentation](https://logos.maciej.codes/) · [Repository](https://github.com/maciejhirsz/logos) |
| Chumsky | Parser combinators and error recovery | [API](https://docs.rs/chumsky/) · [Repository](https://github.com/zesterer/chumsky) |

### Context, effects, resources and observability

These sources are references for the current Nieve design, not compatibility targets. Existing
version references elsewhere in this document are historical; this revision does not claim to have
verified latest stable releases.

| Project | Areas to study | References |
| --- | --- | --- |
| Scala 3 | By-name parameters, context functions, givens, constraints | [Reference](https://docs.scala-lang.org/scala3/reference/), [context functions](https://docs.scala-lang.org/scala3/reference/contextual/context-functions.html), [SIPs](https://docs.scala-lang.org/sips/), [compiler](https://github.com/scala/scala3) |
| Koka | Effect rows, inference and user-defined effect handlers | [Documentation](https://koka-lang.github.io/koka/doc/index.html), [repository](https://github.com/koka-lang/koka) |
| Kotlin Coroutines | Scope, Job, Deferred, supervision, dispatchers, Flow, channels | [Guide](https://kotlinlang.org/docs/coroutines-overview.html), [API](https://kotlinlang.org/api/kotlinx.coroutines/), [repository](https://github.com/Kotlin/kotlinx.coroutines) |
| Effect | Typed requirements, Context, Layer, Scope, MemoMap, Cause and Exit | [Documentation](https://effect.website/docs/), [repository](https://github.com/Effect-TS/effect) |
| ZIO | Resource scopes, layers, interruption and dependency graphs | [Scope](https://zio.dev/reference/resource/scope/), [ZLayer](https://zio.dev/reference/contextual/zlayer/), [repository](https://github.com/zio/zio) |
| Cats Effect | Resource, fibers, cancellation-safe acquisition | [Resource](https://typelevel.org/cats-effect/docs/std/resource), [repository](https://github.com/typelevel/cats-effect) |
| Python contextlib | Context managers and ExitStack | [Documentation](https://docs.python.org/3/library/contextlib.html) |
| JavaScript/TypeScript | Explicit resource management and disposables | [TC39 proposal](https://github.com/tc39/proposal-explicit-resource-management), [TypeScript handbook](https://www.typescriptlang.org/docs/handbook/variable-declarations.html) |
| Lua | To-be-closed variables | [Lua 5.4 reference](https://www.lua.org/manual/5.4/manual.html#3.3.8) |
| error-stack | Typed report context/history, attachments, reclassification | [API](https://docs.rs/error-stack/), [repository](https://github.com/hashintel/hash/tree/main/libs/error-stack) |
| miette | Structured diagnostics, spans, labels, help, rendering | [API](https://docs.rs/miette/), [repository](https://github.com/zkat/miette) |
| tracing / OpenTelemetry | Optional span correlation and structured instrumentation | [tracing](https://docs.rs/tracing/), [OpenTelemetry specification](https://opentelemetry.io/docs/specs/otel/) |
| Tokio | Host async scheduling, blocking pools and cancellation limitations | [Documentation](https://tokio.rs/), [API](https://docs.rs/tokio/), [repository](https://github.com/tokio-rs/tokio) |
| Monty | Host request/resume, external calls, snapshots and pending futures | [Documentation](https://pydantic.dev/docs/monty/), [repository](https://github.com/pydantic/monty) |

Take semantic separation of context, construction and lifetime, not a mandatory Effect wrapper at
every call. Prefer typed named requirements, intrinsic effect handling, and standard-library helpers
written in Nieve over trusted primitives. Rust owns native resources; a Monty-inspired boundary is
not a claim that Monty excludes opaque host object references. Version-specific APIs and FuseVM
feasibility still require direct implementation research.

### Reference maintenance

References are intended to evolve alongside Nieve.

When studying an implementation or making a language design decision, preference should be given to
primary sources:

1. Published language specifications and reference manuals.
2. Accepted language proposals and RFCs.
3. Standard library documentation and API design guidelines.
4. Compiler, runtime, and analyzer source code.
5. Conformance tests and implementation test suites.
6. Design discussions and implementation reports.
7. Secondary educational material.

Where a design decision depends on specific implementation behavior, the relevant release, commit,
proposal, or specification revision should be recorded in the corresponding design document.

Inspiration does not constitute adoption. Each language feature and implementation strategy must be
evaluated independently against Nieve's design goals.
