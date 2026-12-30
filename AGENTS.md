# Repository Agent Guide

Nieve is a semantic-first, embeddable programming language implemented in Rust. The CLI checks
packages, workspaces and loose scripts (syntax and semantic diagnostics, optionally against host
packages) and prints syntax trees and ASTs. The language server works across packages with
incremental sync: diagnostics, hover, definition, references, rename, completion, signature help,
inlay hints and code actions. `nieve run` and `nieve_embed` execute checked scripts on FuseVM.
The CLI supplies a `sys` host package, and embedding applications supply their own host packages.
Entry signatures project to a usage-spec CLI (`nieve spec` prints the KDL).

## Commands

Run `mise install` in a clean checkout to install the pinned Rust, Tree-sitter and Node tools.
Cargo builds generate the parser locally and require the Tree-sitter CLI on PATH.

- `mise run build` / `mise run b` builds the root CLI.
- `mise run test` / `mise run t` runs the Rust tests.
- `mise run test:cli` runs the CLI invocation corpus.
- `mise run bench:incremental` runs release probes for edit latency, the first hover after an edit,
  and Salsa query executions.
- `mise run grammar:test` generates the parser and runs the Tree-sitter test corpus.
- `mise run nvim:build` builds the binary and Neovim parser with the Tree-sitter CLI.
- `mise run nvim:test` verifies the editor integration in headless Neovim.
- `mise run render` regenerates Usage KDL, shell completions, and the man page.
- `mise run site:dev` / `mise run site:build` run the Fumadocs reference under `site/` (Node comes
  from `site/mise.toml`).
- `mise run fmt` formats Rust, Markdown, and TOML.
- `mise run lint` checks Markdown, TOML, Rust, and the generated Usage spec.

## Layout

- `src/main.rs` owns startup. `src/cli.rs` owns `Cli`, `Commands`, and dispatch. `src/cli/` contains
  command arguments and handlers. A command with subcommands keeps each subcommand in its own file
  under the parent command's directory. Shared source loading and output formatting live in
  `src/source.rs` and `src/report.rs`.
- `src/cli/run/mod.rs` owns `nieve run` and implements the `sys` host package declared in
  `src/cli/run/sys/`. Bodyless host functions can declare `#[host::op(name:, since:)]` from
  `nv::lang::host`. The required-operation check compares `Snapshot::required_ops` with
  `Host::implemented_ops`. The CLI exits 69 for a missing implementation before the entry runs.
  `Snapshot::run` compiles reachable checked bodies through `nieve_ir` to FuseVM chunks and
  forwards bodyless calls to the host. Compile-time expressions also lower through `nieve_ir`
  and execute in `nieve_vm` with tracked compiler services supplied by `nieve_analysis`.
  `examples/run/` holds runnable scripts.
- `tests/cli.rs` exercises the built binary with valid and invalid invocations.
- `examples/syntax/` and `examples/semantics/` are the single-file language corpus. Valid files are
  one bit of functionality each (from the grammar, AST, and checker — not one file per reference
  page). Invalid files are one diagnostic code each: the filename stem is the code suffix
  (`escaping_error.nv` → `nv::semantic::escaping_error`). Inspect with `nieve tree` and
  `nieve check`. Packages, modules, workspaces, and host fixtures cover cross-file and project
  graph concerns only.
- `crates/tree-sitter-nieve/` owns the provisional grammar, external scanner and grammar tests.
  Cargo generates the ABI 14 parser and node metadata in `OUT_DIR`. Neovim and web highlighting
  generate their own parsers in isolated temporary directories. Run `mise run grammar:test` after
  changing `grammar.js`. Generated parser sources, headers and metadata stay out of Git.
- `crates/nieve_session/src/corpus_tests.rs` exercises the example corpus through editor queries
  with direct assertions. Add targeted regression assertions for new behavior. The tests run without
  generating an editor snapshot.
- Large generated parser artifacts and vendored FuseVM tests (especially
  `crates/fusevm/tests/v0_12_2_apis.rs`) are best inspected using targeted searches and bounded
  excerpts. Avoid reading them in full or printing unrestricted generated diffs.
- `crates/nieve_base/` holds leaf types shared by every other crate: `FileId`, `VfsPath`,
  `Diagnostic`, source-file classification, and byte/UTF-16 position conversion. It depends on no
  parsing, analysis, or protocol crate.
- `crates/nieve_syntax/` parses source into the tree-sitter tree and the owned AST and provides
  syntax-only editor features. `crates/nieve_analysis/` resolves modules, names, types and effects
  and provides diagnostics, symbol lookup and the editor features that need them.
  `crates/nieve_core_lib/` holds the bundled `nv` package sources, `crates/nieve_docs/` embeds
  `docs/reference`, and `crates/nieve_session/` owns the analysis `Session`: it discovers packages
  and workspaces on disk, reads file text through a `Vfs`, and hands out `Send` snapshots;
  `nieve check`, `tree` and `ast` run on it. `crates/nieve_embed/` is the embedding API: an `Engine`
  holds one `Session` per VM, registers host packages, loads scripts as isolated detached units, and
  returns diagnostics with line and column and the host functions each script reaches; it exposes no
  salsa or tree-sitter types. The CLI and the language server depend on `nieve_analysis` and
  `nieve_session` directly, and `nieve_markdown` only on `nieve_syntax`. Only `nieve_analysis` and
  `nieve_session` depend on salsa, pinned to an exact version; `nieve_analysis::db` holds the inputs
  and tracked queries. The package graph (`package_manifest`, `package_graph`, `package_inputs`)
  supplies file and module identities. A source file stores its incremental parse and ordered item
  inputs. `item_ast(ItemId)` reads one owned item in item-relative byte coordinates. `ItemSpanMap`
  maps between file coordinates and the segmented coordinates used by semantic analysis. The CLI's
  `ast_file` view assembles absolute spans from the same items. `item_tree` assembles body-free
  headers and source fragments for `package_scope`. The scope computes declarations, imports and
  types. Its module and name projections expose visible overload sets, and its signature and struct
  projections compare individual values. `function_body(FunctionId)` returns the callable body in
  item-relative coordinates. `infer_body` caches its result in those coordinates and reads typed
  projections for the names the body uses. `body_file_diagnostics` projects only diagnostics and
  effects for merging; `body_projected_model` caches full bodies for `file_model`. Both read cached
  `infer_body` output and map spans into segmented file coordinates before `file_diagnostics` and
  `file_model` turn positions absolute for editor consumers.
  `function_effects` follows the callable's effect targets and uses a Salsa cycle fixpoint for
  recursion. The declaration pass still uses dense indexes internally, but unrelated insertion or
  removal should not re-run cached bodies. A file with syntax errors also reports semantic
  diagnostics from its recovered tree when they do not overlap syntax errors. Hover and definition
  read the requesting file and the definition's file. Completion and signature help use the
  requesting file's model. References use an index of files by declaration identity. Speculative
  edits (rename and quick-fix verification) run on `db::Fork`, a scratch database that copies the
  input handles lazily and shares parsed text, so nothing outside salsa analyzes a package.
  `Snapshot` also answers editor queries (`nieve_session::ide`: symbols, definitions, references,
  rename, completion, signature help, hints and fixes) and returns `Cancelled` once the session
  changes. `crates/nieve_lsp/` implements the stdio server and one-shot protocol probes on a
  `Session`: open documents overlay disk files, `didChange` edits are applied incrementally
  (`Session::edit_file` reparses with `tree.edit`). A scratch parse of an intact edited function can
  validate local error recovery, and edits that may affect other items use a fresh file parse. Each
  request runs on a snapshot in its own thread and answers `ContentModified` when a change cancels
  it. Analysis keeps no process-wide state other than the append-only `nieve_base::Symbol` interner
  behind `Name`, and never writes files. Code under `semantic/` never reads the disk either:
  packages, manifests and origins come from the package graph, and only `package.rs` and session
  discovery read the disk; the bundled `nv` package is parsed per analysis, and only the language
  server copies it to a read-only `$XDG_CACHE_HOME/nieve/core/<version>-<fingerprint>/` directory
  when a definition points into it. Session discovery recognizes an on-disk copy of the bundled
  package, either the checkout that built the binary (matched by path and manifest, so it can be
  edited in place) or a cache-layout directory whose sources all equal the compiled-in text, and
  loads it as `PackageKind::BundledCopy`. `package_inputs` then reads each copy file in place of
  the compiled-in module at the same relative path, with `ModuleOrigin::Bundled`, so the copy gets
  the bundled manifest's permissions and no reserved-name error. Edits to an open copy are analyzed
  in that copy only; the compiled-in modules and other packages are unchanged. Only session
  discovery can create this kind, so a package that merely calls itself `nv` stays a user package.
- `docs/reference/` supplies embedded help and keyword hover. The Cargo build generates the topic
  index and completion values from page frontmatter. `docs/` outside that directory holds language
  design notes.
- `crates/nieve_markdown/` renders shared Markdown as text lines and styled spans. The CLI applies
  terminal colors or exports JSON. A bare `nieve docs` lists pages. An interactive terminal reader
  is deferred, and `nieve docs list` remains the explicit index command.
- `site/` serves the shared reference through TanStack Start and Fumadocs, and builds Nieve fence
  highlighting from the Tree-sitter grammar and editor query. See `site/README.md` for local
  commands.
- `tasks.toml` owns common mise tasks. Put tasks that need script logic under `xtasks/tasks/`.
- `nieve.usage.kdl`, `completions/`, and `man/man1/nieve.1` are generated. Edit the Rust CLI
  declarations and run `mise run render` when the interface changes.
- `editors/nvim/` provides the `require("nieve").setup()` plugin for Neovim 0.11+. The project-local
  `.lazy.lua` loads it from this checkout. Keep editor setup and UI in Lua and language logic in
  Rust.
- `:NieveDocs [topic]` and `require("nieve").docs(topic)` open the embedded reference without an
  attached language server. The editor uses `nieve docs list` and `nieve docs show <topic>` with
  `--format json` and applies the renderer's byte spans as highlights.
- The Neovim plugin defaults to `inlay_hints = false`. The project-local `.lazy.lua` enables hints
  and maps `<leader>uI` to `:NieveInlayHints` for the current Nieve buffer.
- Document highlights, LSP folding, and incremental selection ranges are on by default. Set
  `document_highlight = false`, `folding = false`, or `selection_range = false` to opt out, and use
  `selection_range_keys` to change the `<C-Space>` and `<C-Backspace>` mappings.
- `docs/` contains the language design. Start with `docs/design/README.md` and read the relevant
  topic document before implementing its examples. The documents identify open decisions and
  provisional syntax.

## Materializing syntax

When a language bit moves from design notes into the frontend (grammar, AST, checker), ship the
user-facing surfaces with it:

- Add focused files under `examples/syntax/` and `examples/semantics/` for that bit (valid forms and
  any new diagnostic codes), following the corpus conventions above.
- Add or extend pages under `docs/reference/` so the topic is available on the Fumadocs site and
  through `nieve docs` (and Neovim `:NieveDocs`). Design notes in `docs/` stay the place for open
  decisions; the reference is what users read.

Do not leave implemented syntax covered only by Rust tests or package narratives.

## Design rules

- Keep the `nieve` binary in the workspace root under `src/`. Put reusable language components under
  `crates/` as they are implemented.
- Use the provisional Tree-sitter grammar for editor syntax inspection. Lower its concrete tree to
  Rust AST nodes with byte spans in `nieve_syntax`. The AST owns its data (identifiers are interned
  `Name`s, literal and documentation text is `SmolStr`), and name resolution and type analysis build
  on it without borrowing source text.
- Share diagnostics and analysis across the CLI, LSP, and future embedding hosts. Keep LSP messages
  and position encoding conversion at the protocol boundary.
- Name built-in diagnostic codes `nv::domain::name`, for example `nv::syntax::missing_token`.
 Declare each one as a `diagnostic` item with `///` documentation and `diagnostic::level` in
 `crates/nieve_core_lib/nv/src/lang/diagnostics/<domain>.nv`. The `nieve_analysis` build script
 generates the `Code` enum from those declarations; analysis reports `Code` variants, not strings.
 Run `NIEVE_BLESS=1 cargo test -p nieve_analysis diagnostics_reference` to regenerate
 `docs/reference/diagnostics.md`. Only non-`.Error` levels are lints that `lint::*` can change.
- Each source file defines a module. Directory names group module paths, and declarations cross file
  boundaries through explicit imports. Follow `docs/reference/syntax/package.md` for package, workspace, and source
  layout.
- Keep host API descriptors available to analysis. The embedding design separates those descriptors
  from executable callbacks. FuseVM is the planned execution foundation. Descriptors are host
  packages: `.nv` modules under a host-chosen name, set with `Session::set_host_api` as the
  high-durability `HostApi` input. Every non-bundled package sees them without a dependency,
  bodyless functions are allowed only there, and `module_host_calls` lists the host functions a
  module reaches.
- Write Nieve source that spans lines in Rust (tests, examples, doctests) as `indoc!`/`formatdoc!`
  raw strings with real newlines and indentation, not one-line strings with `\n` escapes. In doc
  comments, show Nieve in a fenced `nieve` block. Keep escapes only where the bytes matter, such as
  `\r\n` line endings.
- Use `usage-rs` derives for the CLI and the pinned `usage` tool for rendering. The frontend owns
  diagnostic data and the CLI owns text and JSON output.
- Shared reference pages can use a Markdown feature once it renders on the Fumadocs site and through
  `nieve docs` in the terminal and Neovim. Site layout and navigation may use Fumadocs components.
