import trees from '../../.generated/navigation.json';

type Page = { label: string; slug: string };
export type Item = Page | { label: string; collapsed: boolean; items: Item[] };
export type Tree = { id: string; title: string; items: Item[] };

export function pages(items: Item[]): Page[] {
  return items.flatMap((item) => ('items' in item ? pages(item.items) : [item]));
}

export const navigation: Tree[] = trees;

export function href(page: Page, tree: Tree, agent: boolean) {
  const slug = agent ? page.slug.replace(/^docs\//, 'agent/') : page.slug;
  return '/' + slug + '/' + (tree === navigation[0] ? '' : '?tree=' + tree.id);
}
