import assert from 'node:assert/strict';
import sharp from 'sharp';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { fromHtml } from 'hast-util-from-html';
import { visit } from 'unist-util-visit';

const read = (path) => readFileSync(path, 'utf8');
const expected = JSON.parse(read('.generated/examples.json')).flatMap((e) =>
  e.files.map((f) => f.code.replace(/\n$/, '')),
);
const actual = [];
for (const file of readdirSync('dist', { recursive: true })) {
  if (!file.endsWith('index.html')) continue;
  const tree = fromHtml(read('dist/' + file));
  if (file !== 'docs/index.html') {
    const slug = file === 'index.html' ? 'home' : file.slice(0, -'/index.html'.length);
    const path = '/og/' + slug + '/image.webp';
    const html = read('dist/' + file);
    const image = html.match(/property="og:image" content="([^"]+)"/)?.[1];
    assert.ok(image && image.endsWith(path), 'Missing social image for ' + file);
    const { format, width, height } = await sharp('dist' + path).metadata();
    assert.deepEqual([format, width, height], ['webp', 1200, 630]);
  }
  visit(tree, 'element', (node) => {
    const { href } = node.properties;
    if (node.tagName === 'a' && href?.startsWith('/')) {
      const path = 'dist' + href.split(/[?#]/)[0];
      assert.ok(existsSync(path), file + ' links to ' + href);
    }
    if (node.tagName !== 'template' || !node.content) return;
    const lines = [];
    visit(node.content, 'element', (row) => {
      if (row.properties.dataLine === undefined) return;
      let text = '';
      visit(row, 'text', (child) => {
        text += child.value;
      });
      lines.push(text === '\n' ? '' : text);
    });
    if (lines.length) actual.push(lines.join('\n'));
  });
}
assert.ok(expected.length > 0);
assert.deepEqual(actual.sort(), expected.sort());
assert.match(read('dist/docs/lsp/hover.md'), /\]\(\/docs\/syntax\/function\.md\)/);
assert.match(read('dist/docs/syntax/errors.md'), /\]\(\/docs\/lsp\/code_action\.md\)/);
assert.match(read('dist/docs/diagnostics.md'), /nv::semantic::escaping_error/);
const page = read('dist/docs/std/try/index.html');
assert.match(page, /Control flow/);
assert.equal(page.match(/data-active-tree="true"/g)?.length, 1);
assert.match(page, /data-active-tree="false"/);
assert.match(read('dist/agent/std/try/index.html'), /href="\/agent\/std\/try\/"[^>]*aria-current="page"/);
assert.match(page, /data-reading-path="errors"/);
assert.match(page, /href="\/docs\/std\/result\/\?tree=errors"/);
assert.match(page, /class="nv-keyword">fn</);
assert.match(page, /class="nv-string">"MESSAGE"</);
assert.match(page, /data-marked/);
assert.doesNotMatch(page, /Error boundary/);
assert.match(read('dist/agent/std/try.md'), /Error boundary/);
assert.doesNotMatch(read('dist/llms-full.txt'), /Error boundary/);
console.log('Verified ' + actual.length + ' Pierre files and the try audience split');
