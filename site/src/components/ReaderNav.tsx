import { NavigationMenu as Menu } from '@hamur/ui-solid/navigation-menu';
import { Bot, FileText, UserRound } from '@lucide/solid';

export default function ReaderNav(props: { path: string }) {
  const agent = props.path.startsWith('agent/');
  const alternate = props.path.replace(/^[^/]+/, agent ? 'docs' : 'agent');
  return (
    <Menu.Root aria-label="Reading options">
      <Menu.List class="reader-nav">
        {props.path.includes('/std/') && (
          <Menu.Item>
            <Menu.Link href={'/' + alternate + '/'}>
              {agent ? <UserRound size={16} /> : <Bot size={16} />}
              {agent ? 'Read human version' : 'Read agent version'}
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
