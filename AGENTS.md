# Repository Agent Guide

Nieve is a semantic-first, embeddable programming language implemented in Rust. The current project is an editor playground. The `tree`, `ast`, `check`, and `lsp` commands echo their parsed arguments while we explore syntax and tooling.

## Commands

- `mise run build` / `mise run b` builds the root CLI.
- `mise run test` / `mise run t` runs the Rust tests.
- `mise run test:cli` runs the CLI invocation corpus.
- `mise run render` regenerates Usage KDL, shell completions, and the man page.
- `mise run fmt` formats Rust, Markdown, and TOML.
- `mise run lint` checks Markdown, TOML, Rust, and the generated Usage spec.

## Layout

- `src/main.rs` owns startup. `src/cli.rs` owns `Cli`, `Commands`, and dispatch. Each command keeps its arguments and handler together in its own module under `src/cli/`.
- `tests/cli.rs` exercises the built binary with valid and invalid invocations.
- `tasks.toml` owns common mise tasks. Put tasks that need script logic under `xtasks/tasks/`.
- `nieve.usage.kdl`, `completions/`, and `man/man1/nieve.1` are generated. Edit the Rust CLI declarations and run `mise run render` when the interface changes.
- `editors/nvim/` is the Neovim integration. Keep editor setup and UI in Lua and language logic in Rust.
- `docs/` contains the language design. Start with `docs/architecture.md` and read the relevant topic document before implementing its examples. The documents identify open decisions and provisional syntax.

## Design rules

- Keep the `nieve` binary in the workspace root under `src/`. Put reusable language components under `crates/` as they are implemented.
- Use the provisional Tree-sitter grammar for editor syntax inspection. Lower its concrete tree to Rust AST nodes with byte spans in the frontend. Name resolution and type analysis build on that AST.
- Share diagnostics and analysis across the CLI, LSP, and future embedding hosts. Keep LSP messages and position encoding conversion at the protocol boundary.
- Directories define modules. Sibling source files contribute declarations to the same module. Follow `docs/modules.md` for package, workspace, and source layout.
- Keep host API descriptors available to analysis. The embedding design separates those descriptors from executable callbacks. FuseVM is the planned execution foundation.
- Use `usage-rs` derives for the CLI and the pinned `usage` tool for rendering. The playground currently needs only `usage-rs` as a direct Rust dependency.
