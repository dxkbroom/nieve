import { createFileRoute } from '@tanstack/react-router';
import { Callout } from 'fumadocs-ui/components/callout';
import { Card, Cards } from 'fumadocs-ui/components/card';
import { HomeLayout } from 'fumadocs-ui/layouts/home';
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
        <h1 className="text-4xl font-semibold tracking-tight">Guides</h1>
        <p className="mb-8 mt-4 max-w-xl text-lg leading-relaxed text-fd-muted-foreground">
          Learn how Nieve’s callables work through examples you can change and inspect.
        </p>
        <Cards aria-label="Guide chapters" className="grid-cols-1 sm:grid-cols-3">
          {guides.map((guide) => (
            <Card key={guide.slug} href={`/guides/${guide.slug}`} title={guide.title} description={guide.description} />
          ))}
        </Cards>
        <Callout title="Examples are checked">
          Nieve checks the syntax and types of each example during the site build. You can inspect the checker output in the guides.
        </Callout>
      </div>
    </HomeLayout>
  );
}
