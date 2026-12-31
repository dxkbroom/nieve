# Analysis and tools

## How much work should one edit cause?

Start with [Tree-sitter](https://tree-sitter.github.io/tree-sitter/) for incremental parsing.
Then compare [TypeScript Go](https://github.com/microsoft/typescript-go) and
[EmmyLua](https://github.com/EmmyLuaLS/emmylua-analyzer-rust) for the editor experience.
Insert a comment above a function and ask for hover in another module. Which results can
survive a change in byte offsets? In Nieve, measure with `mise run bench:incremental`.

## What should tools share?

Compare [Biome](https://biomejs.dev/), [Oxc](https://oxc.rs/) and
[Mago](https://github.com/carthage-software/mago). Give the parser, linter and formatter a
half-written call with a comment between arguments. What information does each need to preserve
so the editor can fix the call without losing the comment?

## Where should a diagnostic point?

Use [miette](https://docs.rs/miette/) as a reference for labels and source spans. Move a failing
Nieve expression into an MDX example with a multibyte character before the error. Can the CLI,
the editor and the site all point to the same token in the authored file?

## What should follow a dependency into the editor?

Compare [Elixir's local help](https://hexdocs.pm/mix/Mix.Tasks.Help.html),
[ExDoc's pages and modules](https://hexdocs.pm/ex_doc/ExDoc.html) and
[UsageRules](https://hexdocs.pm/usage_rules/readme.html). Ask for the same function from a
terminal, a browser and an agent with the network off. Which facts must agree across all three?
Which advice should appear only when a reader asks for it?
