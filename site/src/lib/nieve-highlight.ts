import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { Language, Parser, Query } from 'web-tree-sitter';

const classes: Record<string, string> = {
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
  attribute: 'nv-function',
  'variable.parameter': 'nv-parameter',
};

type NodeType = { type: string; named: boolean; children?: { types: { type: string; named: boolean }[] } };

// The grammar's generated node types list what a source file holds directly. The terminal
// renderer reads the same file through `nieve_syntax::TOP_LEVEL_ITEMS`.
async function readTopLevelItems() {
  const nodeTypes: NodeType[] = JSON.parse(
    await readFile(resolve(import.meta.dirname, '../../../crates/tree-sitter-nieve/src/node-types.json'), 'utf8'),
  );
  const root = nodeTypes.find((node) => node.named && node.type === 'source_file');
  if (!root?.children) throw new Error('The Nieve grammar does not describe source_file children');
  return new Set(root.children.types.filter((child) => child.named).map((child) => child.type));
}

let highlighter: ReturnType<typeof createHighlighter> | undefined;

async function createHighlighter() {
  await Parser.init();
  const topLevelItems = await readTopLevelItems();
  const language = await Language.load(resolve(import.meta.dirname, '../../.generated/nieve.wasm'));
  const query = new Query(
    language,
    await readFile(resolve(import.meta.dirname, '../../../editors/nvim/queries/nieve/highlights.scm'), 'utf8'),
  );
  const parser = new Parser();
  parser.setLanguage(language);

  return (code: string) => {
    const parsed = parser.parse(code);
    if (!parsed) throw new Error('Could not parse a Nieve reference example');

    // Match the terminal renderer for fences that contain only an expression.
    const prefix = parsed.rootNode.namedChildren.some((node) => node && topLevelItems.has(node.type))
      ? ''
      : 'function example() -> Int {\n';
    const tree = prefix ? parser.parse(`${prefix}${code}\n}`) : parsed;
    try {
      if (!tree) throw new Error('Could not parse a Nieve expression example');
      return withNestedSpans(query.captures(tree.rootNode).flatMap(({ name, node }) => {
        const start = node.startIndex - prefix.length;
        const end = node.endIndex - prefix.length;
        const className = classes[name];
        return className && start >= 0 && end <= code.length ? [{ start, end, className }] : [];
      }).sort((a, b) =>
        a.start - b.start || a.end - b.end ||
        Number(b.className === 'nv-type-interface') - Number(a.className === 'nv-type-interface'),
      ));
    } finally {
      if (tree !== parsed) tree?.delete();
      parsed.delete();
    }
  };
}

type Capture = { start: number; end: number; className: string };

// A string capture contains its escape captures. Split the string around them so the renderer,
// which paints one class per character, shows each escape in its own color.
function withNestedSpans(captures: Capture[]): Capture[] {
  const result: Capture[] = [];
  for (const capture of captures) {
    const outer = result.findLast((item) => item.start <= capture.start && capture.end <= item.end);
    if (!outer || outer.className === capture.className || (outer.start === capture.start && outer.end === capture.end)) {
      result.push(capture);
      continue;
    }
    result.splice(result.indexOf(outer), 1,
      ...[{ ...outer, end: capture.start }, capture, { ...outer, start: capture.end }]
        .filter((item) => item.start < item.end));
  }
  return result.sort((a, b) => a.start - b.start || a.end - b.end);
}

export async function highlightNieve(code: string) {
  highlighter ??= createHighlighter();
  return (await highlighter)(code);
}
