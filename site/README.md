# Nieve Reference

TanStack Start + Fumadocs serves the same Markdown pages in `docs/reference/`
(linked into `content/docs` for Vite) as the CLI and Neovim plugin. The site
builds a WebAssembly parser from the Nieve Tree-sitter grammar and highlights
fences using the Neovim query.

The site-only chapters at `/guides/` live in `content/guides/`. Each
chapter's sections supply the feature index. Keep a shipped behavior in
its owning section and attach a complete example to exercise its rules.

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

Development startup and production builds run `npm run guides:check`.
It builds the repository's Nieve binary, checks every example against
its expected diagnostics, and generates the checker results shown on
the site. Run the same command after editing guide examples.

When adding a Markdown feature to the shared reference, verify its rendering
here, in `nieve docs`, and in `:NieveDocs`.
