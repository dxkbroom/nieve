import { move } from '../lib/movement';
import { LinkCard } from '@hamur/ui-solid/link-card';
import { ArrowUpRight, BookOpen, Boxes, Terminal, Stethoscope } from '@lucide/solid';

const entries = [
  {
    title: 'Syntax',
    href: '/docs/syntax/overview/',
    icon: BookOpen,
    text: 'Explore expressions, functions and types.',
  },
  {
    title: 'Standard library',
    href: '/docs/std/try/',
    icon: Boxes,
    text: 'Handle a typed error with try and Result.',
  },
  {
    title: 'Diagnostics',
    href: '/docs/diagnostics/',
    icon: Stethoscope,
    text: 'Look up a diagnostic by its code.',
  },
  {
    title: 'Language server',
    href: '/docs/lsp/hover/',
    icon: Terminal,
    text: 'Inspect declarations from your editor.',
  },
];

function point(event: Event) {
  const card = event.currentTarget as HTMLElement;
  const active = card.matches(':hover, :focus-within');
  move(card.querySelector('a svg'), active ? 'translate(3px,-3px)' : 'translate(0,0)');
}

export default function Home() {
  return (
    <div class="cards">
      {entries.map((entry) => (
        <LinkCard.Root
          class="card"
          onPointerEnter={point}
          onPointerLeave={point}
          onFocusIn={point}
          onFocusOut={point}
        >
          <entry.icon size={24} />
          <LinkCard.Link href={entry.href}>
            {entry.title}
            <ArrowUpRight size={17} />
          </LinkCard.Link>
          <p>{entry.text}</p>
        </LinkCard.Root>
      ))}
    </div>
  );
}
