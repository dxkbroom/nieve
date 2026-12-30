# Nieve Reference

TanStack Start + Fumadocs serves the same Markdown pages in `docs/reference/`
(linked into `content/reference` for Vite) as the CLI and Neovim plugin. The site
builds a WebAssembly parser from the Nieve Tree-sitter grammar and highlights
fences using the Neovim query.

## Local development

Run from this directory with Cargo and the Tree-sitter CLI on your PATH.
The first WebAssembly build may download the WASI SDK.

```sh
mise install
mise exec -- npm ci --loglevel=error
mise exec -- npm run dev
```

Open <http://localhost:3000>. For a production preview, run
`mise exec -- npm run build` followed by `mise exec -- npm start`.

When adding a Markdown feature to the shared reference, verify its rendering
here, in `nieve docs`, and in `:NieveDocs`.

Restart the dev server after editing a page like [try.mdx](../docs/mdx/try.mdx).
The site builds both audiences from the same checked catalog as the CLI.
Only the human version enters navigation and search.
