import { Select } from '@hamur/ui-solid/select';
import { Collapsible } from '@hamur/ui-solid/collapsible';
import { NavigationMenu as Menu } from '@hamur/ui-solid/navigation-menu';
import { BookOpen, Check, ChevronDown } from '@lucide/solid';
import { href, navigation, pages, type Item, type Tree } from '../lib/navigation';

export default function TreeSwitcher() {
  const url = new URL(location.href);
  const agent = url.pathname.startsWith('/agent/');
  const slug = url.pathname
    .slice(1)
    .replace(/\/$/, '')
    .replace(/^agent\//, 'docs/');
  const trees = navigation.filter((tree, i) => i === 0 || pages(tree.items).length > 0);
  if (trees.length < 2) return null;
  const current =
    trees.find(
      (tree) =>
        tree.id === url.searchParams.get('tree') &&
        pages(tree.items).some((page) => page.slug === slug),
    ) ?? trees[0];
  const options = trees.map((tree) => ({ value: tree.id, label: tree.title }));

  function switchTree(id: string) {
    const tree = trees.find((candidate) => candidate.id === id);
    if (!tree || tree === current) return;
    const all = pages(tree.items);
    const match = all.find((page) => page.slug === slug);
    if (!match && tree !== trees[0]) {
      location.assign(href(all[0], tree, agent));
    } else {
      if (tree === trees[0]) url.searchParams.delete('tree');
      else url.searchParams.set('tree', tree.id);
      location.assign(url);
    }
  }

  return (
    <div class="tree-chooser" data-secondary={current !== trees[0] ? current.id : undefined}>
      <Select.Root items={options} defaultValue={current.id} onValueChange={switchTree}>
        <Select.Trigger class="tree-trigger" aria-label="Documentation section">
          <BookOpen size={16} />
          <Select.Value />
          <Select.Icon>
            <ChevronDown size={16} />
          </Select.Icon>
        </Select.Trigger>
        <Select.Portal>
          <Select.Positioner class="tree-positioner" sideOffset={6}>
            <Select.Popup class="tree-popup">
              <Select.List>
                {options.map((option) => (
                  <Select.Item class="tree-option" value={option.value}>
                    <Select.ItemText>{option.label}</Select.ItemText>
                    <Select.ItemIndicator>
                      <Check size={16} />
                    </Select.ItemIndicator>
                  </Select.Item>
                ))}
              </Select.List>
            </Select.Popup>
          </Select.Positioner>
        </Select.Portal>
      </Select.Root>
      {current !== trees[0] && (
        <Menu.Root aria-label={current.title}>
          <Entries items={current.items} tree={current} slug={slug} agent={agent} />
        </Menu.Root>
      )}
    </div>
  );
}

function Entries(props: { items: Item[]; tree: Tree; slug: string; agent: boolean }) {
  return (
    <Menu.List class="tree-items">
      {props.items.map((item) => (
        <Menu.Item>
          {'items' in item ? (
            <Collapsible.Root
              defaultOpen={!item.collapsed || pages(item.items).some((p) => p.slug === props.slug)}
            >
              <Collapsible.Trigger>
                {item.label}
                <ChevronDown size={14} />
              </Collapsible.Trigger>
              <Collapsible.Panel>
                <Entries {...props} items={item.items} />
              </Collapsible.Panel>
            </Collapsible.Root>
          ) : (
            <Menu.Link
              href={href(item, props.tree, props.agent)}
              active={item.slug === props.slug}
              aria-current={item.slug === props.slug ? 'page' : undefined}
            >
              {item.label}
            </Menu.Link>
          )}
        </Menu.Item>
      ))}
    </Menu.List>
  );
}
