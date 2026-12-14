import { Language, Parser, Query, type Node as SyntaxNode } from 'web-tree-sitter';
import { QUERY_SOURCE } from './generated/query.js';
import { TOP_LEVEL_ITEMS } from './generated/items.js';

/**
 * A capture from `editors/nvim/queries/nieve/highlights.scm`, normalised to a stable name.
 * The names are TextMate-flavoured so a consumer can resolve them against an arbitrary theme.
 */
export type Scope =
  | 'keyword'
  | 'keyword.function'
  | 'constant.builtin'
  | 'comment'
  | 'number'
  | 'string'
  | 'string.escape'
  | 'character'
  | 'punctuation.special'
  | 'type'
  | 'type.interface'
  | 'property'
  | 'function'
  | 'function.call'
  | 'function.builtin'
  | 'attribute'
  | 'variable.parameter'
  | 'operator'
  | 'label'
  | 'none';

const SCOPES: ReadonlySet<string> = new Set<Scope>([
  'keyword',
  'keyword.function',
  'constant.builtin',
  'comment',
  'number',
  'string',
  'string.escape',
  'character',
  'punctuation.special',
  'type',
  'type.interface',
  'property',
  'function',
  'function.call',
  'function.builtin',
  'attribute',
  'variable.parameter',
  'operator',
  'label',
  'none',
]);

/** Offsets are UTF-16 code units, relative to the line's text. */
export interface Span {
  start: number;
  end: number;
  scope: Scope;
}

export interface Line {
  text: string;
  spans: Span[];
}

export interface HighlightError {
  /** UTF-16 offsets in the whole source. */
  start: number;
  end: number;
  /** Zero-based. */
  line: number;
  column: number;
  message: string;
}

export interface Result {
  lines: Line[];
  /** The whole-document spans, before they are split across lines. */
  spans: Span[];
  hasError: boolean;
  errors: HighlightError[];
}

export interface InitOptions {
  /**
   * Path, URL, or bytes of the Nieve parser wasm. Defaults to the `nieve.wasm`
   * shipped next to the built package.
   */
  grammar?: string | URL | Uint8Array;
  /**
   * Path or URL of web-tree-sitter's own runtime wasm. Node finds it on its own;
   * browsers need to pass the URL because bundlers relocate the dependency.
   */
  runtime?: string | URL;
}

interface Capture extends Span {
  order: number;
}

type Highlighter = (code: string) => Result;

let pending: Promise<Highlighter> | undefined;

/** Load the parser once. Safe to call repeatedly; the first options win. */
export function init(options: InitOptions = {}): Promise<void> {
  pending ??= createHighlighter(options);
  return pending.then(
    () => undefined,
    (error: unknown) => {
      pending = undefined;
      throw error;
    },
  );
}

export async function highlightNieve(code: string): Promise<Result> {
  const highlighter = await (pending ??= createHighlighter({}));
  return highlighter(code);
}

/** Alias for `highlightNieve`. */
export const highlight = highlightNieve;

async function createHighlighter(options: InitOptions): Promise<Highlighter> {
  if (options.runtime) {
    const runtime = toUrl(options.runtime);
    await Parser.init({ locateFile: () => runtime });
  } else {
    await Parser.init();
  }

  const language = await Language.load(
    (options.grammar ?? new URL('./nieve.wasm', import.meta.url)) as unknown as string | Uint8Array,
  );
  const query = new Query(language, QUERY_SOURCE);
  const parser = new Parser();
  parser.setLanguage(language);

  return (code: string) => tokenize(parser, query, code);
}

function toUrl(source: string | URL): string {
  return typeof source === 'string' ? source : source.href;
}

function tokenize(parser: Parser, query: Query, code: string): Result {
  const parsed = parser.parse(code);
  if (!parsed) throw new Error('Could not parse Nieve source');

  // Expression snippets are not a source file on their own. Match the terminal renderer
  // by parsing them in a function body, then shift the captures back out of the wrapper.
  const wrapped = !parsed.rootNode.namedChildren.some((node) => node && TOP_LEVEL_ITEMS.has(node.type));
  const prefix = wrapped ? 'function example() -> Int {\n' : '';
  const suffix = wrapped ? '\n}' : '';
  const tree = wrapped ? parser.parse(prefix + code + suffix) : parsed;
  if (!tree) {
    parsed.delete();
    throw new Error('Could not parse Nieve source');
  }

  try {
    const captures: Capture[] = [];
    for (const { name, node } of query.captures(tree.rootNode)) {
      const scope = SCOPES.has(name) ? (name as Scope) : undefined;
      if (!scope) continue;
      // web-tree-sitter reports UTF-16 offsets, which is also how JavaScript slices strings.
      const start = node.startIndex - prefix.length;
      const end = node.endIndex - prefix.length;
      if (start < 0 || end > code.length || start > end) continue;
      captures.push({ start, end, scope, order: captures.length });
    }

    captures.sort(
      (a, b) =>
        a.start - b.start ||
        a.end - b.end ||
        Number(b.scope === 'type.interface') - Number(a.scope === 'type.interface') ||
        a.order - b.order,
    );

    const spans = splitNested(captures).map(({ start, end, scope }) => ({ start, end, scope }));
    const errors = collectErrors(tree.rootNode, prefix.length, code.length);

    return { lines: linesOf(code, spans), spans, hasError: tree.rootNode.hasError, errors };
  } finally {
    if (tree !== parsed) tree.delete();
    parsed.delete();
  }
}

/**
 * Captures nest: a string contains its escapes and interpolation holes, and an interpolation contains
 * the code inside it. Partition the text at every capture boundary and give each piece the smallest
 * capture that covers it, so a renderer never has to deal with overlapping spans. `none` resets the
 * string colour over the rest of an interpolation.
 */
function splitNested(captures: Capture[]): Capture[] {
  if (captures.length === 0) return [];
  const boundaries = [...new Set(captures.flatMap((capture) => [capture.start, capture.end]))].sort(
    (a, b) => a - b,
  );
  const pieces: Capture[] = [];
  for (let index = 0; index < boundaries.length - 1; index++) {
    const start = boundaries[index];
    const end = boundaries[index + 1];
    if (start >= end) continue;
    let best: Capture | undefined;
    for (const capture of captures) {
      if (capture.start > start || capture.end < end) continue;
      if (!best || narrower(capture, best)) best = capture;
    }
    if (!best) continue;
    const previous = pieces[pieces.length - 1];
    if (previous && previous.scope === best.scope && previous.end === start) previous.end = end;
    else pieces.push({ start, end, scope: best.scope, order: best.order });
  }
  return pieces;
}

function narrower(candidate: Capture, current: Capture): boolean {
  const candidateWidth = candidate.end - candidate.start;
  const currentWidth = current.end - current.start;
  if (candidateWidth !== currentWidth) return candidateWidth < currentWidth;
  const candidateRank = (candidate.scope === 'type.interface' ? 1e9 : 0) + candidate.order;
  const currentRank = (current.scope === 'type.interface' ? 1e9 : 0) + current.order;
  return candidateRank > currentRank;
}

function linesOf(code: string, spans: Span[]): Line[] {
  const result: Line[] = [];
  let offset = 0;
  for (const text of code.split('\n')) {
    const start = offset;
    const end = start + text.length;
    const lineSpans: Span[] = [];
    for (const span of spans) {
      if (span.end <= start || span.start >= end) continue;
      const spanStart = Math.max(span.start, start) - start;
      const spanEnd = Math.min(span.end, end) - start;
      if (spanStart < spanEnd) lineSpans.push({ start: spanStart, end: spanEnd, scope: span.scope });
    }
    result.push({ text, spans: lineSpans });
    offset = end + 1;
  }
  return result;
}

function collectErrors(root: SyntaxNode, prefixLength: number, codeLength: number): HighlightError[] {
  const errors = new Map<string, HighlightError>();
  const visit = (node: SyntaxNode) => {
    if (node.type === 'ERROR' || node.isMissing) {
      const start = node.startIndex - prefixLength;
      const end = node.endIndex - prefixLength;
      if (start >= 0 && start <= codeLength) {
        const text = node.isMissing ? '' : node.text.slice(0, 60);
        const error: HighlightError = {
          start,
          end: Math.min(Math.max(end, start), codeLength),
          line: node.startPosition.row - (prefixLength ? 1 : 0),
          column: node.startPosition.column,
          message: node.isMissing ? `missing ${node.type}` : `unexpected ${JSON.stringify(text)}`,
        };
        errors.set(`${error.start}:${error.end}:${error.message}`, error);
      }
    }
    for (const child of node.children) visit(child);
  };
  visit(root);
  return [...errors.values()].sort((a, b) => a.start - b.start);
}
