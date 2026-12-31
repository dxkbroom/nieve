import { Tabs } from '@hamur/ui-solid/tabs';
import { Button } from '@hamur/ui-solid/button';
import { Check, Copy, FileCode } from '@lucide/solid';
import { animate } from 'motion/mini';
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
  let request = 0;
  onCleanup(() => {
    request++;
    clearTimeout(timer);
  });

  async function copy(event: MouseEvent) {
    const button = event.currentTarget as HTMLElement;
    const current = ++request;
    clearTimeout(timer);
    let copied = false;
    try {
      await navigator.clipboard.writeText(props.code);
      copied = true;
    } catch {
      // Keep the copy icon available for another attempt.
    }
    if (current !== request) return;

    const feedback = (visible: boolean) => {
      const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
      const transition = (selector: string, shown: boolean, hidden: string) =>
        animate(
          button.querySelector<HTMLElement>(selector)!,
          { opacity: shown ? 1 : 0, transform: shown ? 'none' : hidden },
          { duration: reduced ? 0 : shown ? 0.2 : 0.16, ease: 'easeOut' },
        );

      const checked = visible && copied;
      transition('.copy-rest', !checked, 'translateY(-3px) scale(.8)');
      transition('.copy-check', checked, 'translateY(3px) scale(.8)');
      return transition('[role="status"]', visible, 'translateX(4px)');
    };

    setStatus(copied ? 'Copied' : 'Copy failed');
    feedback(true);
    timer = setTimeout(async () => {
      await feedback(false);
      if (request === current) setStatus('');
    }, 1500);
  }
  return (
    <Button class="copy-code" onClick={copy} aria-label="Copy code">
      <span role="status">{status()}</span>
      <span class="copy-icon" aria-hidden="true">
        <span class="copy-rest"><Copy size={16} /></span>
        <span class="copy-check"><Check size={16} /></span>
      </span>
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
