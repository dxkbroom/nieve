import { createHash } from 'node:crypto';
import { preloadFile } from '@pierre/diffs/ssr';
import { fromHtml } from 'hast-util-from-html';
import { toHtml } from 'hast-util-to-html';
import { visit } from 'unist-util-visit';
import { highlightNieve } from '../src/lib/nieve-highlight.ts';

export const styles = new Map();

// Pierre owns the layout and gutter. Replace only its plaintext line contents,
// keeping the editor's Tree-sitter query as the single source of Nieve scopes.
export async function renderFile({ name, code, diagnostics }, highlights = []) {
  const contents = code.replace(/\n$/, '');
  const { prerenderedHTML } = await preloadFile({
    file: { name, contents, lang: 'text' },
    options: { disableFileHeader: true },
  });
  const tree = fromHtml(prerenderedHTML, { fragment: true });
  const captures = await highlightNieve(contents);
  const lines = contents.split('\n');
  let offset = 0;
  let index = 0;
  let count = 0;
  visit(tree, 'element', (node) => {
    if (node.tagName === 'style') {
      const css = node.children[0].value;
      const href = '/pierre-' + createHash('sha256').update(css).digest('hex').slice(0, 12) + '.css';
      styles.set(href, css);
      node.tagName = 'link';
      node.properties = { rel: 'stylesheet', href };
      node.children = [];
    }
    if (node.properties.dataLine === undefined) return;
    const line = lines[count++];
    if (Number(node.properties.dataLine) !== count || line === undefined)
      throw new Error('Unexpected Pierre line layout in ' + name);
    if (highlights.includes(count)) node.properties.dataMarked = '';
    let cursor = 0;
    const children = [];
    while (index < captures.length && captures[index].start < offset + line.length) {
      const { start, end, className } = captures[index++];
      if (start > offset + cursor)
        children.push({ type: 'text', value: line.slice(cursor, start - offset) });
      children.push({
        type: 'element',
        tagName: 'span',
        properties: { className: [className] },
        children: [{ type: 'text', value: line.slice(start - offset, end - offset) }],
      });
      cursor = end - offset;
    }
    if (cursor < line.length) children.push({ type: 'text', value: line.slice(cursor) });
    if (line.length) node.children = children;
    offset += line.length + 1;
  });
  if (count !== lines.length || index !== captures.length)
    throw new Error('Incomplete Nieve highlighting in ' + name);
  const colors = [...new Set(captures.map((c) => c.className))]
    .map((name) => '.' + name + '{color:var(--' + name + ')}')
    .join('');
  const html =
    toHtml(tree) +
    '<style>:host{color-scheme:inherit}' +
    colors +
    '[data-marked]{background:color-mix(in srgb,var(--sl-color-accent) 16%,transparent)}</style>';
  return { name, code, diagnostics, html };
}
