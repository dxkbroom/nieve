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
  type: 'nv-type',
  'type.interface': 'nv-type-interface',
  function: 'nv-function',
  'function.call': 'nv-function',
  'variable.parameter': 'nv-parameter',
};

const topLevelItems = new Set([
  'module_import',
  'operation_activation',
  'core_directive',
  'project_directive',
  'function_declaration',
  'struct_declaration',
  'enum_declaration',
  'const_declaration',
  'collection_impl',
  'operation_declaration',
  'operation_impl',
  'inherent_impl',
  'type_declaration',
  'trait_declaration',
  'trait_impl',
  'attribute_declaration',
]);

let highlighter: ReturnType<typeof createHighlighter> | undefined;

async function createHighlighter() {
  await Parser.init();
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
      return query.captures(tree.rootNode).flatMap(({ name, node }) => {
        const start = node.startIndex - prefix.length;
        const end = node.endIndex - prefix.length;
        const className = classes[name];
        return className && start >= 0 && end <= code.length ? [{ start, end, className }] : [];
      }).sort((a, b) =>
        a.start - b.start || a.end - b.end ||
        Number(b.className === 'nv-type-interface') - Number(a.className === 'nv-type-interface'),
      );
    } finally {
      if (tree !== parsed) tree?.delete();
      parsed.delete();
    }
  };
}

export async function highlightNieve(code: string) {
  highlighter ??= createHighlighter();
  return (await highlighter)(code);
}
