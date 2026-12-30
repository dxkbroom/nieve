import { mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { catalog } from './build-nieve.mjs';
import { resolve } from 'node:path';

const read = path => JSON.parse(readFileSync(path, 'utf8'));
const pages = read(catalog);
mkdirSync('.generated', { recursive: true });
writeFileSync('.generated/mdx.json', JSON.stringify(pages));
const reference = resolve('../docs/reference');
const human = 'content/reference';
const agent = 'content/agent';

for (const root of [human, agent]) {
  rmSync(root, { recursive: true, force: true });
  mkdirSync(root + '/std', { recursive: true });
}
for (const entry of readdirSync(reference)) {
  if (entry !== 'meta.json') symlinkSync(resolve(reference, entry), human + '/' + entry);
}
const meta = read(reference + '/meta.json');
meta.pages.splice(1, 0, 'std');
writeFileSync(human + '/meta.json', JSON.stringify(meta));
writeFileSync(human + '/std/meta.json', JSON.stringify({ title: 'Standard library' }));

function codeView({ files, active, height, title, highlights, diagnostics }) {
  const names = files.map(file => file.name);
  const index = Math.max(0, names.indexOf(active));
  const tabs = files.map(({ code, diagnostics: messages }, i) => {
    let fence = '```';
    while (code.includes(fence)) fence += '`';
    const lines = i === index ? highlights.join(',') : '';
    const output = diagnostics && messages.length ? `\n\n<pre>{${JSON.stringify(messages.join('\n'))}}</pre>` : '';
    return `<Tab style={{maxHeight: ${height ?? 'undefined'}, overflow: 'auto'}}>

${fence}nieve line-numbers highlight=${lines}
${code.trimEnd()}
${fence}${output}

</Tab>`;
  });
  return `<Tabs items={${JSON.stringify(names)}} defaultIndex={${index}} label={${JSON.stringify(title)}}>

${tabs.join('\n\n')}

</Tabs>`;
}

for (const { path, metadata, blocks } of pages) {
  if (!/^[\w-]+\.mdx$/.test(path)) throw new Error(`Invalid reference path: ${path}`);
  const header = Object.entries(metadata).map(([key, value]) => key + ': ' + JSON.stringify(value));
  for (const [root, audience] of [[human, 'human'], [agent, 'agent']]) {
    const body = blocks
      .filter(block => block.audience === 'shared' || block.audience === audience)
      .map(({ line, markdown, viewer }) =>
        `<SourceLine line={${line}} />\n\n${viewer ? codeView(viewer) : markdown}`);
    writeFileSync(`${root}/std/${path}`, ['---', ...header, '---', '', body.join('\n\n'), ''].join('\n'));
  }
}
