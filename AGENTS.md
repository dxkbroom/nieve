# Working on Nieve

Nieve is an embeddable language implemented in Rust. Use `mise install` in a fresh checkout.
Run Cargo through `mise exec -- cargo …` when the pinned tools aren't already on PATH.
The build generates a Tree-sitter parser locally.

## Everyday edits

- `mise run build` builds `target/debug/nieve`. Probe with `check`, `tree`, `ast` or `lsp`.
- Run focused Rust tests while editing. Use `mise run test` for the suite, `mise run test:cli`
  for invocations, `mise run fmt` to format and `mise run lint` to check.
- Use `mise run grammar:test` after changing the grammar, `mise run nvim:test` for editor changes
  and `mise run bench:incremental` for analysis performance. See `tasks.toml` for other tasks.
- CLI commands use `usage-rs` in `src/cli/`. Give each subcommand its own file. Update
  `tests/cli.rs` and run `mise run render` for interface changes. Commit the resulting spec,
  schema, completions and man page changes. Keep generated parsers and MDX catalogs out of Git.

## Changing the language

- Check existing behavior against the bundled declarations in `crates/nieve_core_lib/nv/src/`,
  the example corpus and a focused probe. The CLI and site publish shipped behavior.
- Keep the grammar in `crates/tree-sitter-nieve` and lower to owned syntax with byte spans in
  `nieve_syntax`. Share semantics in `nieve_analysis`. Keep disk access out of semantic queries.
  Discover packages in `nieve_session`. Keep host API descriptions separate from callbacks.
- Keep protocol conversion in `nieve_lsp` and Neovim UI in Lua. Add editor regressions to
  `crates/nieve_session/src/corpus_tests.rs` or the relevant focused tests. Prefer assertions
  over large snapshots. Inspect large vendored FuseVM tests with bounded searches.
- Add focused examples under `examples/syntax/` and `examples/semantics/`. Use one feature per
  valid file and one code per invalid file, named for its suffix. Use packages for cross-file
  behavior. Write multiline Nieve in Rust with raw `indoc!` or `formatdoc!` strings.
- Declare `nv::domain::name` diagnostics with `///` docs and a level under
  `crates/nieve_core_lib/nv/src/lang/diagnostics/`. Report generated `Code` variants.
  Regenerate the catalog with `NIEVE_BLESS=1 cargo test -p nieve_analysis diagnostics_reference`.
  Use `#[diagnostic::expect(...)]` for intentional diagnostics in checked examples.

## Where writing belongs

- Keep setup and a runnable example in the README. Keep agent instructions actionable.
- Put shared language topics in `docs/reference/`. For checked standard library examples and
  audience-specific advice, follow [MDX authoring](docs/mdx/README.md). Share common text.
  Reserve aliases for lookups the target page actually answers.
- Ship reference updates alongside syntax. Verify `nieve docs show <topic>` and the agent view
  with `--agent`. Check `nieve docs coverage` and `mise run site:build`. New markup must work
  in the terminal, Neovim and the site.
- Explore open ideas in [docs/design](docs/design/README.md). Treat sketches as hypotheses.
  Retire settled sections when examples and reference take over. Keep durable decisions rare.
