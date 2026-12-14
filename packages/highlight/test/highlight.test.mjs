import test from 'node:test';
import assert from 'node:assert/strict';
import { highlightNieve, init } from '../dist/index.js';

await init();

const scopeAt = (result, index) =>
  result.spans.find((span) => span.start <= index && index < span.end)?.scope;
const textOf = (code, result, scope) =>
  result.spans
    .filter((span) => span.scope === scope)
    .map((span) => code.slice(span.start, span.end));

test('a source file has no errors and captures the declaration', async () => {
  const code = `pub function main(_ args: Vec<String>) -> Unit {\n    let x = 1;\n    x\n}`;
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  assert.deepEqual(result.errors, []);
  assert.equal(scopeAt(result, code.indexOf('main')), 'function');
  assert.equal(scopeAt(result, code.indexOf('Unit')), 'type');
  assert.equal(scopeAt(result, code.indexOf('1')), 'number');
});

test('an expression is parsed inside a function body', async () => {
  const code = 'foo.bar(1)';
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  assert.equal(result.lines.length, 1);
  assert.equal(scopeAt(result, code.indexOf('bar')), 'function.call');
  assert.equal(scopeAt(result, code.indexOf('1')), 'number');
});

test('interpolation splits the string around the hole', async () => {
  const code = `function in_pattern(_ s: String) -> Int {\n    match s {\n        "a \\(1)" -> 1,\n        _ -> 0,\n    }\n}`;
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  const hole = code.indexOf('\\(1)');
  assert.equal(scopeAt(result, hole), 'punctuation.special');
  assert.equal(scopeAt(result, hole + 2), 'number');
  assert.deepEqual(textOf(code, result, 'comment'), []);
  assert.ok(textOf(code, result, 'string').some((text) => text.includes('"a ')));
});

test('a char literal with an escape highlights the rest of the line', async () => {
  const code = `let f = 'c\\(1)';        // chars do not interpolate\nlet g = 2;`;
  const result = await highlightNieve(code);
  assert.equal(scopeAt(result, code.indexOf('//')), 'comment');
  assert.equal(scopeAt(result, code.indexOf('2')), 'number');
});

test('comments and operators are captured', async () => {
  const code = `// a comment\nfunction f(_ x: Int) -> Int throws FsError {\n    x\n}`;
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  assert.equal(scopeAt(result, 0), 'comment');
  assert.equal(scopeAt(result, code.indexOf('->')), 'operator');
  assert.equal(scopeAt(result, code.indexOf('throws')), 'keyword');
});

test('non-ASCII text keeps offsets aligned', async () => {
  const code = `// arrow → here\nfunction f(_ x: Int) -> Int { x }`;
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  const comment = result.lines[0];
  assert.equal(comment.text, '// arrow → here');
  assert.deepEqual(comment.spans, [{ start: 0, end: comment.text.length, scope: 'comment' }]);
  assert.equal(result.lines[1].text, 'function f(_ x: Int) -> Int { x }');
});

test('attribute paths are captured', async () => {
  const code = `#[meta::doc(#:md("hello"))]\npub function main() -> Unit {}`;
  const result = await highlightNieve(code);
  assert.equal(result.hasError, false);
  assert.equal(scopeAt(result, code.indexOf('meta')), 'attribute');
});
