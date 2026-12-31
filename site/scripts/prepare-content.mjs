import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, posix } from 'node:path';
import { fromMarkdown } from 'mdast-util-from-markdown';
import { visit } from 'unist-util-visit';
import { stringify } from 'yaml';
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

async function format(body, source, exportText = false) {
  const edits = [];
  visit(fromMarkdown(body), (node) => {
    let replacement;
    if (!exportText && node.type === 'code' && node.lang === 'nieve') {
      const title = /title="([^"]+)"/.exec(node.meta)?.[1];
      replacement = example({ title, files: [{ name: title ?? 'nieve', code: node.value }] });
    } else if (node.type === 'link' && !/^(?:[a-z]+:|\/)/i.test(node.url) && /\.mdx?(#|$)/.test(node.url)) {
      const [file, hash] = node.url.split('#');
      const target = sources.get(posix.join(posix.dirname(source), file));
      if (!target) throw new Error(source + ' links to unknown page ' + node.url);
      const href = '/docs/' + target + (exportText ? '.md' : '/') + (hash ? '#' + hash : '');
      replacement = body
        .slice(node.position.start.offset, node.position.end.offset)
        .replace(node.url, href);
    } else return;
    edits.push({ ...node.position, replacement });
  });
  for (const { start, end, replacement } of edits.reverse())
    body = body.slice(0, start.offset) + (await replacement) + body.slice(end.offset);
  if (exportText) return body;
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

const pages = JSON.parse(read(catalog));
const paths = new Map();
const sources = new Map();
const used = new Set();
for (const page of pages) {
  const { path, metadata } = page;
  if (!/^(?:[\w-]+\/)*[\w-]+\.mdx?$/.test(path)) throw new Error('Invalid reference path: ' + path);
  const slug = (path.endsWith('.mdx') ? 'std/' : '') + path.replace(/\.mdx?$/, '');
  if (used.has(slug)) throw new Error('Duplicate reference slug: ' + slug);
  used.add(slug);
  paths.set(metadata.id, slug);
  page.source = metadata.id.split('::')[0] + '/docs/reference/' + path;
  sources.set(page.source, slug);
}
const nav = JSON.parse(read(navigation));
function entry(item) {
  if (item.kind === 'group') {
    return { label: item.title, collapsed: !item.expanded, items: item.items.map(entry) };
  }
  if (!paths.has(item.id)) throw new Error('Missing navigation target ' + item.id);
  return { label: item.label, slug: 'docs/' + paths.get(item.id) };
}
write(
  '.generated/navigation.json',
  JSON.stringify(
    nav.trees.map((tree) => ({ id: tree.id, title: tree.title, items: tree.items.map(entry) })),
  ),
);

for (const { path, metadata, blocks, source } of pages) {
  const route = paths.get(metadata.id);
  if (path.endsWith('.md')) {
    const body = blocks[0].markdown;
    publish(
      'docs/' + route,
      metadata,
      await format(body, source, true),
      await format(body, source),
    );
    continue;
  }
  for (const audience of ['human', 'agent']) {
    const agent = audience === 'agent';
    const slug = (agent ? 'agent/' : 'docs/') + route;
    const visible = blocks.filter((b) => b.audience === 'shared' || b.audience === audience);
    const parts = [];
    for (const { line, viewer, markdown } of visible) {
      parts.push(
        '<div id="L' + line + '"></div>',
        viewer ? await example(viewer) : await format(markdown, source),
      );
    }
    const markdown = await format(visible.map((b) => b.markdown).join('\n\n'), source, true);
    publish(slug, metadata, markdown, parts.join('\n\n'), {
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
