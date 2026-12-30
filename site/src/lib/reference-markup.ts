import type { Element, Root, Text } from 'hast';
import { highlightNieve } from './nieve-highlight';

const alertTitles: Record<string, string> = {
  NOTE: 'Note',
  TIP: 'Tip',
  IMPORTANT: 'Important',
  WARNING: 'Warning',
  CAUTION: 'Caution',
};

function element(tagName: string, children: Element['children'], properties: Element['properties'] = {}): Element {
  return { type: 'element', tagName, children, properties };
}

function text(value: string): Text {
  return { type: 'text', value };
}

function styleAlert(quote: Element) {
  const paragraph = quote.children.find((child) => child.type === 'element');
  const first = paragraph?.children[0];
  if (paragraph?.tagName !== 'p' || first?.type !== 'text') return;

  const match = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\](?:\n|$)/.exec(first.value);
  if (!match) return;

  const kind = match[1];
  first.value = first.value.slice(match[0].length);
  if (!paragraph.children.some((child) => child.type !== 'text' || child.value)) {
    quote.children.splice(quote.children.indexOf(paragraph), 1);
  }
  quote.tagName = 'aside';
  quote.properties.className = ['reference-alert', `reference-alert-${kind.toLowerCase()}`];
  quote.children.unshift(element('p', [text(alertTitles[kind])], { className: ['reference-alert-title'] }));
}

function rewriteMarkdownHref(node: Element) {
  const href = node.properties.href;
  if (typeof href !== 'string' || /^(https?:|mailto:|#)/.test(href)) return;
  node.properties.href = href.replace(/\.mdx?(?=#|$)/, '');
}

async function styleFence(pre: Element) {
  const code = pre.children[0];
  if (code?.type !== 'element' || code.tagName !== 'code') return;
  const value = code.children[0];
  if (value?.type !== 'text') return;

  const languages = code.properties.className;
  const lang = Array.isArray(languages)
    ? languages.find((value) => typeof value === 'string' && value.startsWith('language-'))
    : undefined;
  const language = typeof lang === 'string' ? lang.slice('language-'.length) : '';
  const meta = (code.data as { meta?: string } | undefined)?.meta ?? '';
  const title = /title="([^"]*)"/.exec(meta)?.[1] ?? language;
  if (title) pre.properties.title = title;
  const lineNumbers = /(?:^|\s)line-numbers(?:\s|$)/.test(meta);
  const highlighted = /highlight=([0-9,]+)/.exec(meta)?.[1].split(',').map(Number);
  const classes = new Set(
    Array.isArray(pre.properties.className)
      ? pre.properties.className.filter((value): value is string => typeof value === 'string')
      : typeof pre.properties.className === 'string'
        ? [pre.properties.className]
        : [],
  );
  classes.add('not-fumadocs-codeblock');
  pre.properties.className = [...classes];

  const source = value.value.replace(/\n$/, '');
  const captures = language === 'nieve' ? await highlightNieve(source) : [];
  let offset = 0;
  code.children = source.split('\n').flatMap((line, index) => {
    const children: Element['children'] = [];
    let consumed = 0;
    for (const capture of captures) {
      if (capture.start >= offset + line.length) break;
      const start = Math.max(consumed, capture.start - offset);
      const end = Math.min(capture.end - offset, line.length);
      if (start >= end) continue;
      children.push(text(line.slice(consumed, start)));
      children.push(element('span', [text(line.slice(start, end))], { className: [capture.className] }));
      consumed = end;
    }
    children.push(text(line.slice(consumed)));
    offset += line.length + 1;
    const span = element('span', children, { className: ['line', 'reference-code-line'] });
    if (highlighted?.includes(index + 1)) span.properties['data-highlighted-line'] = '';
    if (lineNumbers) {
      span.children.unshift(
        element('span', [text(String(index + 1))], { className: ['reference-code-number'] }),
      );
    }
    return index === 0 ? [span] : [text('\n'), span];
  });
}

export function referenceMarkup() {
  return async (tree: Root) => {
    const fences: Promise<void>[] = [];
    function visit(parent: Pick<Root, 'children'>) {
      for (const node of parent.children) {
        if (node.type !== 'element') {
          // MDX components such as Tab also contain ordinary Markdown nodes.
          if ('children' in node) visit(node);
          continue;
        }
        if (node.tagName === 'a') rewriteMarkdownHref(node);
        if (node.tagName === 'blockquote') styleAlert(node);
        if (node.tagName === 'pre') fences.push(styleFence(node));
        else visit(node);
      }
    }
    visit(tree);
    await Promise.all(fences);
  };
}
