# Nieve reference

Run `mise run site:dev` from the repository root. Open <http://localhost:3000/docs/std/try/>
to compare the human and agent pages. Restart after changing reference sources.

Astro and Starlight build static pages from `docs/reference` and the CLI's checked MDX catalog.
Solid 2 and Hamur provide reader controls. Pierre renders examples with the same Tree-sitter
query as Neovim. Only human pages enter search.

Run `mise run site:build` to build and check the output, then `mise exec -- npm start` in
`site/` to preview it. The initial grammar build may download the WASI SDK.

Set `SITE_URL` to the public origin when deploying to emit absolute social image URLs.
