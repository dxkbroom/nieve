import { createSignal, onSettled } from 'solid-js';
import { activeTree, navigation } from '../lib/navigation';
import { NavigationMenu as Menu } from '@hamur/ui-solid/navigation-menu';
import { Bot, FileText, UserRound } from '@lucide/solid';

export default function ReaderNav(props: { path: string }) {
  const [search, setSearch] = createSignal('');
  const agent = () => props.path.startsWith('agent/');
  const alternate = () => props.path.replace(/^[^/]+/, agent() ? 'docs' : 'agent');
  onSettled(() => {
    function syncTree() {
      const tree = activeTree(new URL(location.href));
      setSearch(tree === navigation[0] ? '' : '?tree=' + tree.id);
    }
    syncTree();
    window.addEventListener('popstate', syncTree);
    return () => window.removeEventListener('popstate', syncTree);
  });
  return (
    <Menu.Root aria-label="Reading options">
      <Menu.List class="reader-nav">
        {props.path.includes('/std/') && (
          <Menu.Item>
            <Menu.Link href={'/' + alternate() + '/' + search()}>
              {agent() ? <UserRound size={16} /> : <Bot size={16} />}
              {agent() ? 'Read human version' : 'Read agent version'}
            </Menu.Link>
          </Menu.Item>
        )}
        <Menu.Item>
          <Menu.Link href={'/' + props.path + '.md'}>
            <FileText size={16} />
            Markdown
          </Menu.Link>
        </Menu.Item>
      </Menu.List>
    </Menu.Root>
  );
}
