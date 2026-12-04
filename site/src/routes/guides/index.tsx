import { createFileRoute, Link } from '@tanstack/react-router';
import { HomeLayout } from 'fumadocs-ui/layouts/home';
import { ArrowRight } from 'lucide-react';
import { guides } from '../../../content/guides';
import { baseOptions } from '@/lib/layout.shared';

export const Route = createFileRoute('/guides/')({
  component: GuideIndex,
  head: () => ({
    meta: [
      { title: 'Guides | Nieve' },
      { name: 'description', content: 'Learn how functions, closures, and composition work in Nieve.' },
    ],
  }),
});

function GuideIndex() {
  return (
    <HomeLayout {...baseOptions()}>
      <div className="mx-auto w-full max-w-4xl px-6 py-12 sm:py-20">
        <h1 className="text-4xl font-semibold tracking-tight sm:text-5xl">Guides</h1>
        <p className="mt-4 max-w-xl text-lg leading-relaxed text-fd-muted-foreground">
          Learn how Nieve’s callables work through examples you can change and inspect.
        </p>
        <ul aria-label="Guide chapters" className="mt-10 divide-y border-y">
          {guides.map((guide) => (
            <li key={guide.slug}>
              <Link
                to="/guides/$chapter"
                params={{ chapter: guide.slug }}
                className="group flex items-center justify-between gap-4 px-2 py-6 hover:bg-fd-accent/50 focus-visible:outline-2 focus-visible:outline-fd-ring"
              >
                <span>
                  <span className="block text-xl font-semibold">{guide.title}</span>
                  <span className="mt-1 block text-fd-muted-foreground">{guide.description}</span>
                </span>
                <ArrowRight aria-hidden className="size-5 shrink-0 text-fd-muted-foreground group-hover:text-fd-primary" />
              </Link>
            </li>
          ))}
        </ul>
        <p className="mt-6 text-sm leading-relaxed text-fd-muted-foreground">
          Examples are checked for syntax and types. Nieve currently checks programs without executing them.
        </p>
      </div>
    </HomeLayout>
  );
}
