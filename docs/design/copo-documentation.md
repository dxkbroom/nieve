# Can a copo teach its users offline?

Working direction. A developer with Nieve and a local copo should be able to read and build
its docs with no network, Node installation or separate generator. The bundled `nv`, `sys` and
`cli` copos should use the same authoring path. Compiler permissions remain separate.

## One declaration, several ways in

- Keep shared Markdown in `///`. Generate signatures, contracts and source locations from analysis.
- Let authored MDX augment a declaration or describe a concept such as `nv::syntax::match`.
- Let a guide such as `nv::handling_errors` teach several subjects. Combine the page's
  `defineGuide({ teaches })` with each `<Section teaches={...}>`. Prefer a section link when
  available. A mention or incidental call alone should never advertise a guide as teaching it.

Resolve references and guides separately. Keep the copo and Nieve identifiers in the canonical
name. Derive web slugs for guides and concepts at the presentation boundary. Test two copos
with the same guide name and a guide sharing its name with a reference.

## Who chooses the audience?

Apply shared plus Human or Agent blocks before searching, ranking and exporting. Check that
an agent-only phrase has zero human matches. Keep dependency guidance queryable on demand.
Ordinary hover stays shared. Revisit a symbol-specific LSP query if an editor needs agent prose.

Before adding documentation attributes, collect cases where a single agent hint warrants its
own augmentation file. Can one MDX page address several related declarations instead? Keep
MDX out of source comments.

## Distribution experiment

A prebuilt reader embedded in a Rust exporter displayed new copos without rebuilding
the JavaScript. The experiment passed rendered Markdown and kept navigation in the browser.
Use Astro and Starlight for the site. Preserve typed blocks, source spans and
teaching relationships in the catalog. Use the same catalog for terminal and web output.

The current MDX query scope assumes `src/main.nv`. Test a library with no entry point, two
overloads and a renamed re-export. Resolve subjects by declaration identity in the owning copo.
A directory name or the first visible overload can silently send readers to the wrong page.
