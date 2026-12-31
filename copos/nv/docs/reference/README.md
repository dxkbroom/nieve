# Author a copo reference page

Place Markdown or MDX in your copo’s `docs/reference/`, including subdirectories.
Prefix each ID with the copo name, such as `atlas::start`. Order topics in
[docs.config.ts](../../docs.config.ts). Preview with `nieve docs ref --copo . atlas::start`.
The same flag scopes `list`, `search` and `nav`.

Use [Markdown](syntax/function.md) for shared prose. For checked examples or audience-specific
advice, start with [try.mdx](try.mdx) and its [example](try/src/main.nv).

By default, `declaration()` queries `src/main.nv`, then `src/lib.nv`, or a sole module.
Use `files('atlas')` to show the copo's sources. For a standalone example, put a copo
beside the page in a directory with the same stem. It supplies both queries instead.

Put shared explanations and examples at
the top level. Wrap only the text that changes in `<Human>` or `<Agent>`.

Open the page in Neovim with `mdx_analyzer` enabled. The local TypeScript
project supplies [component and import definitions](nieve.d.ts). Go to
definition opens the authoring API. Cargo checks examples and compiles the
pages automatically. Compare `cargo run -- docs ref try` with
`cargo run -- docs ref try --agent`. Commit only the source page and examples.

Run `nieve docs coverage` to find unresolved `Related` topics, Nieve fences outside checked
components and public functions or inherent methods without a dedicated page. Coverage matches
canonical IDs such as `nv::control::not` and `nv::outcome::Option::unwrap_or`. Overloads count once.
A shared explanation may be enough for several methods. Use this list to investigate gaps.

Use `nieve docs lookup path/to/file.nv name` to inspect the declarations visible to a caller.
Omit the name to see local callables. Lookup reads source without executing it.
