import { highlightNieve as highlight, init, type Scope } from 'nieve-highlight';

const classes: Partial<Record<Scope, string>> = {
  keyword: 'nv-keyword',
  'keyword.function': 'nv-keyword',
  'constant.builtin': 'nv-keyword',
  comment: 'nv-comment',
  number: 'nv-number',
  string: 'nv-string',
  character: 'nv-string',
  'string.escape': 'nv-string-escape',
  // The delimiters of an interpolation hole, `\(` and `)`, share the escape color.
  'punctuation.special': 'nv-string-escape',
  none: 'nv-plain',
  type: 'nv-type',
  'type.interface': 'nv-type-interface',
  function: 'nv-function',
  'function.call': 'nv-function',
  'function.builtin': 'nv-function',
  attribute: 'nv-function',
  'variable.parameter': 'nv-parameter',
};

let ready: Promise<void> | undefined;

/**
 * The reference site's capture list: absolute offsets into `code` plus the CSS class for each
 * capture. The grammar, query, and wasm live in `nieve-highlight`; this file only chooses classes.
 */
export async function highlightNieve(code: string) {
  ready ??= init();
  await ready;
  const result = await highlight(code);
  const captures: { start: number; end: number; className: string }[] = [];
  let offset = 0;
  for (const line of result.lines) {
    for (const span of line.spans) {
      const className = classes[span.scope];
      if (className) captures.push({ start: offset + span.start, end: offset + span.end, className });
    }
    offset += line.text.length + 1;
  }
  return captures;
}
