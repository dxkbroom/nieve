# Nieve Reference

Fumadocs serves the same Markdown pages in `../docs/reference/` as the CLI and Neovim plugin. The website builds a WebAssembly parser from the Nieve Tree-sitter grammar and highlights fences using the Neovim query.

## Local development

Run from this directory with the Tree-sitter CLI available on your PATH. The first WebAssembly build may download the WASI SDK.

```sh
mise install
mise exec -- npm ci
mise exec -- npm run dev
```

Open <http://localhost:3000>. For a production preview, run `mise exec -- npm run build` followed by `mise exec -- npm start`.

When adding a Markdown feature to the shared reference, verify its rendering here, in `nieve docs`, and in `:NieveDocs`.
