import { createFileRoute, notFound, useLocation } from '@tanstack/react-router';
import type { Item, Root } from 'fumadocs-core/page-tree';
import { Card, Cards } from 'fumadocs-ui/components/card';
import { Heading } from 'fumadocs-ui/components/heading';
import { SidebarItem } from 'fumadocs-ui/components/sidebar/base';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { DocsBody, DocsDescription, DocsPage, DocsTitle } from 'fumadocs-ui/layouts/docs/page';
import { guides } from '../../../content/guides';
import { verbosityLevels, type Domain, type Verbosity } from '../../../content/guides/model';
import { GuideProbe, GuideProse } from '@/components/guide-example';
import { GuideSettings } from '@/components/guide-settings';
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

        <GuideSettings
          domain={domain}
          verbosity={verbosity}
          onDomainChange={(domain) => changeSearch({ domain })}
          onVerbosityChange={(verbosity) => changeSearch({ verbosity })}
        />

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
