import { Button } from '@hamur/ui-solid/button';
import { PanelLeft, Search } from '@lucide/solid';
import { createSignal, onSettled } from 'solid-js';

export function SidebarControls(props: {
  position: 'sidebar' | 'mobile' | 'toolbar';
  search: string;
}) {
  const [collapsed, setCollapsed] = createSignal(false);
  const [drawer, setDrawer] = createSignal(false);
  const desktop = props.position !== 'mobile';

  onSettled(() => {
    const frame = document.querySelector('docs-frame')!;
    const pane = document.getElementById('starlight__sidebar')!;
    const sync = () => {
      setCollapsed(frame.hasAttribute('data-collapsed'));
      setDrawer(pane.matches(':popover-open'));
    };
    frame.addEventListener('sidebar-change', sync);
    pane.addEventListener('toggle', sync);
    sync();
    return () => {
      frame.removeEventListener('sidebar-change', sync);
      pane.removeEventListener('toggle', sync);
    };
  });

  return (
    <>
      {props.position !== 'sidebar' && (
        <Button class="docs-icon-button" data-docs-search aria-label={props.search}>
          <Search size={16} />
        </Button>
      )}
      <Button
        class="docs-icon-button"
        data-docs-collapse={desktop ? '' : undefined}
        data-docs-drawer={desktop ? undefined : ''}
        aria-controls="starlight__sidebar"
        aria-expanded={(desktop ? !collapsed() : drawer()) ? 'true' : 'false'}
        aria-label={
          desktop ? (collapsed() ? 'Expand sidebar' : 'Collapse sidebar') : 'Open sidebar'
        }
        popovertarget={desktop ? undefined : 'starlight__sidebar'}
      >
        <PanelLeft size={16} />
      </Button>
    </>
  );
}

export function SidebarSearch(props: { label: string; ctrl: string }) {
  return (
    <Button class="sidebar-search" data-docs-search>
      <Search size={16} />
      <span>{props.label}</span>
      <span class="search-shortcut" aria-hidden="true">
        <kbd>
          {typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/.test(navigator.platform)
            ? '⌘'
            : props.ctrl}
        </kbd>
        <kbd>K</kbd>
      </span>
    </Button>
  );
}

export function DrawerClose() {
  return (
    <Button
      class="docs-icon-button drawer-close"
      popovertarget="starlight__sidebar"
      popovertargetaction="hide"
      aria-label="Close sidebar"
    >
      <PanelLeft size={16} />
    </Button>
  );
}
