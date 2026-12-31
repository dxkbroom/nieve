import type { StarlightRouteData } from '@astrojs/starlight/route-data';
import { Select } from '@hamur/ui-solid/select';
import { Collapsible } from '@hamur/ui-solid/collapsible';
import { NavigationMenu as Menu } from '@hamur/ui-solid/navigation-menu';
import { BookOpen, Check, ChevronRight, ChevronsUpDown, FileText, GitBranch } from '@lucide/solid';
import { Show, createEffect, createSignal, onSettled } from 'solid-js';
import { activeTree, href, navigation, pages, type Item, type Tree } from '../lib/navigation';

type Entries = StarlightRouteData['sidebar'];

function readingPath(items: Item[], tree: Tree, slug: string, agent: boolean): Entries {
  return items.map((item) =>
    'items' in item
      ? {
          ...item,
          type: 'group',
          entries: readingPath(item.items, tree, slug, agent),
          badge: undefined,
        }
      : {
          type: 'link',
          label: item.label,
          href: href(item, tree, agent),
          isCurrent: item.slug === slug,
          attrs: {},
          badge: undefined,
        },
  );
}

function hasCurrent(entries: Entries): boolean {
  return entries.some((entry) =>
    entry.type === 'link' ? entry.isCurrent : hasCurrent(entry.entries),
  );
}

function TreeIcon(props: { tree: Tree }) {
  return (
    <Show when={props.tree === navigation[0]} fallback={<GitBranch size={18} />}>
      <BookOpen size={18} />
    </Show>
  );
}

export default function TreeSwitcher(props: { sidebar: Entries; id: string }) {
  const agent = props.id.startsWith('agent/');
  const slug = props.id.replace(/^agent\//, 'docs/');
  const trees = navigation.filter((tree, i) => i === 0 || pages(tree.items).length > 0);
  const options = trees.map((tree) => ({ value: tree.id, label: tree.title }));
  const [current, setCurrent] = createSignal(trees[0]);
  let scroller!: HTMLDivElement;

  function revealCurrent() {
    const active = scroller.querySelector('[data-active-tree="true"] [aria-current="page"]');
    if (!active) return;
    const row = active.getBoundingClientRect();
    const viewport = scroller.getBoundingClientRect();
    if (row.top < viewport.top) scroller.scrollTop += row.top - viewport.top;
    else if (row.bottom > viewport.bottom) scroller.scrollTop += row.bottom - viewport.bottom;
  }

  createEffect(
    () => current(),
    () => {
      scroller.scrollTop = 0;
      revealCurrent();
    },
  );

  onSettled(() => {
    const sync = () => setCurrent(activeTree(new URL(location.href)));
    const pane = document.getElementById('starlight__sidebar');
    window.addEventListener('popstate', sync);
    pane?.addEventListener('toggle', revealCurrent);
    sync();
    return () => {
      window.removeEventListener('popstate', sync);
      pane?.removeEventListener('toggle', revealCurrent);
    };
  });

  function switchTree(id: string) {
    const tree = trees.find((candidate) => candidate.id === id);
    if (!tree || tree === current()) return;
    const url = new URL(location.href);
    if (tree === trees[0]) url.searchParams.delete('tree');
    else url.searchParams.set('tree', tree.id);
    if (activeTree(url) !== tree) {
      location.assign(href(pages(tree.items)[0], tree, agent));
      return;
    }
    history.pushState(null, '', url);
    window.dispatchEvent(new PopStateEvent('popstate'));
  }

  return (
    <>
      {trees.length > 1 && (
        <Select.Root items={options} value={current().id} onValueChange={switchTree}>
          <Select.Trigger class="tree-trigger" aria-label="Documentation section">
            <TreeIcon tree={current()} />
            <Select.Value />
            <Select.Icon>
              <ChevronsUpDown size={16} />
            </Select.Icon>
          </Select.Trigger>
          <Select.Positioner
            class="tree-positioner"
            positionMethod="fixed"
            alignItemWithTrigger={false}
            align="start"
            sideOffset={4}
          >
            <Select.Popup class="tree-popup">
              <Select.List>
                {trees.map((tree) => (
                  <Select.Item class="tree-option" value={tree.id}>
                    <TreeIcon tree={tree} />
                    <Select.ItemText>{tree.title}</Select.ItemText>
                    <Select.ItemIndicator class="tree-check">
                      <Check size={16} />
                    </Select.ItemIndicator>
                  </Select.Item>
                ))}
              </Select.List>
            </Select.Popup>
          </Select.Positioner>
        </Select.Root>
      )}
      <div class="section-tree" ref={scroller}>
        <Menu.Root aria-label={current().title}>
          {trees.map((tree) => (
            <div data-active-tree={tree === current() ? 'true' : 'false'}>
              <TreeRows
                entries={
                  tree === trees[0] ? props.sidebar : readingPath(tree.items, tree, slug, agent)
                }
              />
            </div>
          ))}
        </Menu.Root>
      </div>
    </>
  );
}

function TreeRows(props: { entries: Entries }) {
  return (
    <Menu.List class="tree-items">
      {props.entries.map((entry) => (
        <Menu.Item>
          {entry.type === 'group' ? (
            <Collapsible.Root defaultOpen={!entry.collapsed || hasCurrent(entry.entries)}>
              <Collapsible.Trigger class="tree-row">
                <GitBranch size={16} />
                <span>{entry.label}</span>
                <ChevronRight size={14} class="folder-caret" />
              </Collapsible.Trigger>
              <Collapsible.Panel class="tree-panel">
                <TreeRows entries={entry.entries} />
              </Collapsible.Panel>
            </Collapsible.Root>
          ) : (
            <Menu.Link
              class="tree-row"
              href={entry.href}
              active={entry.isCurrent}
              aria-current={entry.isCurrent ? 'page' : undefined}
            >
              <FileText size={16} />
              <span>{entry.label}</span>
            </Menu.Link>
          )}
        </Menu.Item>
      ))}
    </Menu.List>
  );
}
