import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, posix } from 'node:path';
import { fromMarkdown } from 'mdast-util-from-markdown';
import { visit } from 'unist-util-visit';
import { parse, stringify } from 'yaml';
import { catalog, navigation } from './build-nieve.mjs';
import { renderFile, styles } from './pierre.mjs';

const read = (path) => readFileSync(path, 'utf8');
const root = 'src/content/docs';
const examples = [];
const index = [];
const full = [];
const exportsDir = '.generated/public';
for (const dir of [root, exportsDir]) rmSync(dir, { recursive: true, force: true });

function write(path, text) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
}

async function example(viewer) {
  const files = [];
  for (const file of viewer.files) {
    const marks = file.name === viewer.active ? viewer.highlights : [];
    files.push(await renderFile(file, marks));
  }
  const id = examples.push({ ...viewer, files }) - 1;
  return '<div data-example="' + id + '"></div>';
}

async function format(body, slug) {
  const edits = [];
  visit(fromMarkdown(body), (node) => {
    let replacement;
    if (node.type === 'code' && node.lang === 'nieve') {
      const title = /title="([^"]+)"/.exec(node.meta)?.[1];
      replacement = example({ title, files: [{ name: title ?? 'nieve', code: node.value }] });
    } else if (node.type === 'link' && /\.mdx?(#|$)/.test(node.url)) {
      const href = posix.join(dirname('/' + slug), node.url.replace(/\.mdx?(?=#|$)/, '/'));
      replacement = body
        .slice(node.position.start.offset, node.position.end.offset)
        .replace(node.url, href);
    } else return;
    edits.push({ ...node.position, replacement });
  });
  for (const { start, end, replacement } of edits.reverse())
    body = body.slice(0, start.offset) + (await replacement) + body.slice(end.offset);
  return body.replace(/^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/gm, '> **$1**');
}

function publish(slug, metadata, markdown, body, sidebar) {
  const { title, description } = metadata;
  const agent = slug.startsWith('agent/');
  const header = { title, description, sidebar, pagefind: !agent };
  write(root + '/' + slug + '.md', '---\n' + stringify(header) + '---\n\n' + body + '\n');
  const text = '# ' + title + ' (/' + slug + '/)\n\n' + markdown.trim() + '\n';
  for (const ext of ['.md', '.txt']) write(exportsDir + '/' + slug + ext, text);
  if (!agent) {
    index.push('- [' + title + '](/' + slug + '.md): ' + description);
    full.push(text);
  }
}

async function directory(path = '') {
  const base = '../docs/reference/' + path;
  const { pages } = JSON.parse(read(base + 'meta.json'));
  for (const [order, name] of pages.entries()) {
    const file = base + name;
    if (['syntax', 'lsp'].includes(name)) {
      await directory(name + '/');
      continue;
    }
    const [, header, body] = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(read(file + '.md'));
    const slug = 'docs/' + path + name;
    publish(slug, parse(header), body, await format(body, slug), { order });
  }
}

await directory();
const pages = JSON.parse(read(catalog));
const paths = new Map(pages.map((page) => [page.metadata.id, page.path.slice(0, -4)]));
const nav = JSON.parse(read(navigation));
function entry(item) {
  if (item.kind === 'group') {
    return { label: item.title, collapsed: !item.expanded, items: item.items.map(entry) };
  }
  if (!paths.has(item.id)) throw new Error('Missing navigation target ' + item.id);
  return { label: item.label, slug: 'docs/std/' + paths.get(item.id) };
}
write(
  '.generated/navigation.json',
  JSON.stringify(
    nav.trees.map((tree) => ({ id: tree.id, title: tree.title, items: tree.items.map(entry) })),
  ),
);

for (const { path, metadata, blocks } of pages) {
  if (!/^[\w-]+\.mdx$/.test(path)) throw new Error('Invalid reference path: ' + path);
  for (const audience of ['human', 'agent']) {
    const agent = audience === 'agent';
    const slug = (agent ? 'agent/' : 'docs/') + 'std/' + path.slice(0, -4);
    const visible = blocks.filter((b) => b.audience === 'shared' || b.audience === audience);
    const parts = [];
    for (const { line, viewer, markdown } of visible) {
      parts.push(
        '<div id="L' + line + '"></div>',
        viewer ? await example(viewer) : await format(markdown, slug),
      );
    }
    publish(slug, metadata, visible.map((b) => b.markdown).join('\n\n'), parts.join('\n\n'), {
      hidden: agent,
    });
  }
}
write(exportsDir + '/llms.txt', '# Nieve\n\n' + index.join('\n') + '\n');
write(exportsDir + '/llms-full.txt', full.join('\n'));
for (const [path, css] of styles) write(exportsDir + path, css);
write('.generated/examples.json', JSON.stringify(examples));
write(
  root + '/index.md',
  `---
title: Nieve reference
description: Language and editor documentation, also available offline through nieve docs.
template: splash
pagefind: false
---
`,
);
