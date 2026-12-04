import { createFileRoute, notFound, useLocation } from '@tanstack/react-router';
import type { Item, Root } from 'fumadocs-core/page-tree';
import { Card, Cards } from 'fumadocs-ui/components/card';
import { Heading } from 'fumadocs-ui/components/heading';
import { SidebarItem } from 'fumadocs-ui/components/sidebar/base';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { DocsBody, DocsDescription, DocsPage, DocsTitle } from 'fumadocs-ui/layouts/docs/page';
import { useId } from 'react';
import { guides } from '../../../content/guides';
import { domains, verbosityLevels, type Domain, type Verbosity } from '../../../content/guides/model';
import { GuideProbe, GuideProse } from '@/components/guide-example';
import { baseOptions } from '@/lib/layout.shared';

interface GuideSearch {
  domain?: Domain;
  verbosity?: Verbosity;
}

const chapters = guides.map((guide): Item => ({
  type: 'page',
  name: guide.title,
  description: guide.description,
  url: `/guides/${guide.slug}`,
}));

const guideTree: Root = {
  name: 'Guides',
  children: [
    { type: 'page', name: 'All guides', url: '/guides' },
    { type: 'separator', name: 'Chapters' },
    ...chapters,
  ],
};

export const Route = createFileRoute('/guides/$chapter')({
  validateSearch: (search: Record<string, unknown>): GuideSearch => {
    const domain = search.domain === 'requests' || search.domain === 'text' ? search.domain : undefined;
    const verbosity = verbosityLevels.find((level) => level === search.verbosity);
    return { domain, verbosity };
  },
  loader: ({ params }) => {
    const index = guides.findIndex((guide) => guide.slug === params.chapter);
    if (index === -1) throw notFound();
    return index;
  },
  head: ({ loaderData }) => {
    const guide = loaderData === undefined ? undefined : guides[loaderData];
    return guide ? {
      meta: [
        { title: `${guide.title} | Nieve Guides` },
        { name: 'description', content: guide.description },
      ],
    } : {};
  },
  component: GuideChapter,
});

function chapterHref(url: string, { domain, verbosity }: GuideSearch) {
  const params = new URLSearchParams();
  if (domain) params.set('domain', domain);
  if (verbosity) params.set('verbosity', verbosity);
  return params.size > 0 ? `${url}?${params}` : url;
}

function GuideSidebarItem({ item }: { item: Item }) {
  const search = Route.useSearch();
  const active = useLocation({ select: (location) => location.pathname.replace(/\/$/, '') }) === item.url;

  return (
    <SidebarItem
      href={item.url === '/guides' ? item.url : chapterHref(item.url, search)}
      active={active}
      aria-current={active ? 'page' : undefined}
      className="rounded-lg p-2 text-fd-muted-foreground transition-colors hover:bg-fd-accent/50 hover:text-fd-accent-foreground data-[active=true]:bg-fd-primary/10 data-[active=true]:text-fd-primary"
    >
      {item.name}
    </SidebarItem>
  );
}

function GuideChapter() {
  const index = Route.useLoaderData();
  const guide = guides[index];
  const search = Route.useSearch();
  const { domain = 'requests', verbosity = 'Guided' } = search;
  const walkthrough = guide.walkthroughs[domain];
  const navigate = Route.useNavigate();
  const verbosityId = useId();
  const domainId = useId();

  const toc = [
    { depth: 2, title: 'Walkthrough', url: '#walkthrough' },
    ...guide.sections.map((section) => ({ depth: 2, title: section.title, url: `#${section.id}` })),
  ];

  function footerItem(item?: Item) {
    return item && { ...item, url: chapterHref(item.url, search) };
  }

  function changeSearch(update: GuideSearch) {
    void navigate({
      search: (current) => ({ ...current, ...update }),
      replace: true,
      resetScroll: false,
      hash: true,
    });
  }

  return (
    <DocsLayout {...baseOptions()} tree={guideTree} sidebar={{ components: { Item: GuideSidebarItem } }}>
      <DocsPage
        toc={toc}
        footer={{ items: { previous: footerItem(chapters[index - 1]), next: footerItem(chapters[index + 1]) } }}
      >
        <DocsTitle>{guide.title}</DocsTitle>
        <DocsDescription className="mb-2">{guide.description}</DocsDescription>

        <div className="grid items-start gap-4 rounded-xl border bg-fd-card p-4 sm:grid-cols-2">
          <div>
            <div className="flex items-baseline justify-between gap-2">
              <label htmlFor={verbosityId} className="text-sm font-medium">Verbosity</label>
              <output htmlFor={verbosityId} className="text-sm text-fd-muted-foreground">{verbosity}</output>
            </div>
            <input
              id={verbosityId}
              className="mt-2 min-h-6 w-full cursor-pointer accent-fd-primary"
              type="range"
              min={0}
              max={verbosityLevels.length - 1}
              step={1}
              value={verbosityLevels.indexOf(verbosity)}
              aria-valuetext={verbosity}
              onChange={(event) => changeSearch({ verbosity: verbosityLevels[Number(event.currentTarget.value)] })}
            />
            <div aria-hidden className="flex justify-between text-xs text-fd-muted-foreground">
              {verbosityLevels.map((level) => <span key={level}>{level}</span>)}
            </div>
          </div>
          <div>
            <label htmlFor={domainId} className="text-sm font-medium">Example domain</label>
            <select
              id={domainId}
              className="mt-2 block w-full rounded-md border bg-fd-background px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-fd-ring"
              value={domain}
              onChange={(event) => changeSearch({ domain: event.currentTarget.value as Domain })}
            >
              {Object.entries(domains).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </select>
          </div>
        </div>

        <nav aria-labelledby="feature-index" className="my-4">
          <div className="mb-3 flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
            <h2 id="feature-index" className="text-lg font-semibold">Feature index</h2>
            <a href="#walkthrough" className="text-sm text-fd-muted-foreground underline underline-offset-4 hover:text-fd-primary">
              Jump to walkthrough
            </a>
          </div>
          <Cards className="gap-2">
            {guide.sections.map((section) => (
              <Card key={section.id} href={`#${section.id}`} title={section.title} description={section.index} className="px-3 py-2" />
            ))}
          </Cards>
        </nav>

        <DocsBody className="min-w-0">
          <section aria-labelledby="walkthrough">
            <Heading as="h2" id="walkthrough">Walkthrough</Heading>
            <GuideProse {...walkthrough} verbosity={verbosity} />
            <GuideProbe key={domain} probe={walkthrough.probe} verbosity={verbosity} />
          </section>

          {guide.sections.map((section) => (
            <section key={section.id} aria-labelledby={section.id}>
              <Heading as="h2" id={section.id}>{section.title}</Heading>
              <GuideProse {...section} verbosity={verbosity} />
              <GuideProbe probe={section.probe} verbosity={verbosity} />
              {section.reference && (
                <p className="text-sm">
                  <a href={`/docs/${section.reference.path}`}>{section.reference.label} in the reference</a>
                </p>
              )}
            </section>
          ))}
        </DocsBody>
      </DocsPage>
    </DocsLayout>
  );
}
