# Author a standard library page

Start with [try.mdx](try.mdx) and its [example](try/src/main.nv). Give the page
and example directory the same stem. Put shared explanations and examples at
the top level. Wrap only the text that changes in `<Human>` or `<Agent>`.

Open the page in Neovim with `mdx_analyzer` enabled. The local TypeScript
project supplies [component and import definitions](nieve.d.ts). Go to
definition opens the authoring API. Cargo checks examples and compiles the
pages automatically. Compare `cargo run -- docs show try` with
`cargo run -- docs show try --agent`. Commit only the source page and examples.

Run `nieve docs coverage` to find unresolved `Related` topics, Nieve fences outside checked
components and public functions or inherent methods without a dedicated page. Coverage matches
canonical IDs such as `nv::control::not` and `nv::outcome::Option::unwrap_or`. Overloads count once.
A shared explanation may be enough for several methods. Use this list to investigate gaps.

Use `nieve docs lookup path/to/file.nv name` to inspect the declarations visible to a caller.
Omit the name to see local callables. Lookup reads source without executing it.
