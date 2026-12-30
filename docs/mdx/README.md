# Author a standard library page

Start with [try.mdx](try.mdx) and its [example](try/src/main.nv). Give the page
and example directory the same stem. Put shared explanations and examples at
the top level. Wrap only the text that changes in `<Human>` or `<Agent>`.

Open the page in Neovim with `mdx_analyzer` enabled. The local TypeScript
project supplies [component and import definitions](nieve.d.ts). Go to
definition opens the authoring API. Run `mise run render:docs` from the repo
root to resolve declarations and check Nieve examples, then compare
`cargo run -- docs show try` with `cargo run -- docs show try --agent`.
Commit the regenerated `crates/nieve_docs/mdx.json` with the page.
