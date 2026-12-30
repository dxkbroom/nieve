import { Tabs } from '@hamur/ui-solid/tabs';
import { Button } from '@hamur/ui-solid/button';
import { Check, Copy, FileCode } from '@lucide/solid';
import { move } from '../lib/movement';
import { createSignal, onCleanup } from 'solid-js';

type Source = { name: string; code: string; html: string; diagnostics?: string[] };
type Example = {
  title?: string;
  files: Source[];
  active?: string;
  height?: number | null;
  diagnostics?: boolean;
};

function CopyCode(props: { code: string }) {
  const [status, setStatus] = createSignal('');
  let timer: ReturnType<typeof setTimeout>;
  onCleanup(() => clearTimeout(timer));
  async function copy(event: MouseEvent) {
    const button = event.currentTarget as HTMLElement;
    try {
      await navigator.clipboard.writeText(props.code);
      setStatus('Copied');
      move(button.querySelector('.copy-icon'), ['scale(.6) rotate(-15deg)', 'scale(1.15)', 'scale(1)']);
    } catch {
      setStatus('Copy failed');
    }
    clearTimeout(timer);
    timer = setTimeout(() => setStatus(''), 1500);
  }
  return (
    <Button class="copy-code" onClick={copy} aria-label="Copy code">
      <span role="status">{status()}</span>
      <span class="copy-icon">{status() === 'Copied' ? <Check size={16} /> : <Copy size={16} />}</span>
    </Button>
  );
}

export default function Example(props: Example) {
  const panel = (file: Source) => (
    <div class="source" style={{ 'max-height': props.height ? props.height + 'px' : undefined }}>
      <div class="pierre">
        <template shadowrootmode="open" innerHTML={file.html} />
      </div>
      {props.diagnostics && file.diagnostics?.length ? <pre>{file.diagnostics.join('\n')}</pre> : null}
    </div>
  );
  const first = props.files[0];
  const [active, setActive] = createSignal(props.active ?? first.name);
  return (
    <section class="example">
      <div class="caption">
        <FileCode size={16} />
        {props.title ?? 'nieve'}
        <CopyCode code={(props.files.find((f) => f.name === active()) ?? first).code} />
      </div>
      {props.files.length === 1 ? (
        panel(first)
      ) : (
        <Tabs.Root defaultValue={active()} onValueChange={(value) => setActive(String(value))}>
          <Tabs.List class="files" aria-label={props.title ?? 'Example files'}>
            {props.files.map((file) => (
              <Tabs.Tab class="file" value={file.name}>
                {file.name}
              </Tabs.Tab>
            ))}
            <Tabs.Indicator class="tab-marker" />
          </Tabs.List>
          {props.files.map((file) => (
            <Tabs.Panel value={file.name} keepMounted>
              {panel(file)}
            </Tabs.Panel>
          ))}
        </Tabs.Root>
      )}
    </section>
  );
}
