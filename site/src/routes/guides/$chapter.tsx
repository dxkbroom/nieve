import { createFileRoute, Link, notFound } from '@tanstack/react-router';
import { HomeLayout } from 'fumadocs-ui/layouts/home';
import { ArrowDown, ArrowLeft, ArrowRight } from 'lucide-react';
import { useId, type ComponentProps } from 'react';
import { guides } from '../../../content/guides';
import { domains, verbosityLevels, type Domain, type Verbosity } from '../../../content/guides/model';
import { GuideProbe, GuideProse } from '@/components/guide-example';
import { baseOptions } from '@/lib/layout.shared';

interface GuideSearch {
  domain?: Domain;
  verbosity?: Verbosity;
}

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

const focus = 'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-fd-ring';

function ChapterLink({
  chapter,
  search,
  ...props
}: ComponentProps<'a'> & { chapter: string; search: GuideSearch }) {
  return <Link {...props} to="/guides/$chapter" params={{ chapter }} search={search} />;
}

function GuideChapter() {
  const index = Route.useLoaderData();
  const guide = guides[index];
  const previous = guides[index - 1];
  const next = guides[index + 1];
  const search = Route.useSearch();
  const { domain = 'requests', verbosity = 'Guided' } = search;
  const walkthrough = guide.walkthroughs[domain];
  const navigate = Route.useNavigate();
  const verbosityId = useId();
  const domainId = useId();
  const changeSearch = (update: GuideSearch) => {
    void navigate({
      search: (current) => ({ ...current, ...update }),
      replace: true,
      resetScroll: false,
      hash: true,
    });
  };

  return (
    <HomeLayout {...baseOptions()}>
      <div className="mx-auto w-full max-w-5xl px-5 pb-16 pt-8 sm:px-8 sm:pt-14">
        <article>
          <header className="mb-8 border-b pb-7">
            <Link to="/guides" className={`inline-flex items-center gap-2 text-sm text-fd-muted-foreground hover:text-fd-primary ${focus}`}>
              <ArrowLeft aria-hidden className="size-4" /> All guides
            </Link>
            <h1 className="mt-5 text-4xl font-semibold tracking-tight sm:text-5xl">{guide.title}</h1>
            <p className="mt-4 max-w-2xl text-lg leading-relaxed text-fd-muted-foreground">{guide.description}</p>
            <nav aria-label="Guide chapters" className="mt-6 flex flex-wrap gap-x-6 gap-y-2 text-sm">
              {guides.map((item) => (
                <ChapterLink
                  key={item.slug}
                  chapter={item.slug}
                  search={search}
                  aria-current={item.slug === guide.slug ? 'page' : undefined}
                  className={`rounded-sm pt-1 underline-offset-4 hover:underline ${focus} ${item.slug === guide.slug ? 'font-semibold underline' : 'text-fd-muted-foreground'}`}
                >
                  {item.title}
                </ChapterLink>
              ))}
            </nav>
          </header>

          <div className="mb-9 grid items-start gap-6 rounded-xl border bg-fd-card p-4 sm:grid-cols-2 sm:px-6 sm:py-5">
            <div>
              <div className="flex items-baseline justify-between gap-2">
                <label htmlFor={verbosityId} className="text-sm font-semibold">Verbosity</label>
                <output htmlFor={verbosityId} className="text-sm text-fd-muted-foreground">{verbosity}</output>
              </div>
              <input
                id={verbosityId}
                className="guide-verbosity mt-3 w-full cursor-pointer accent-fd-primary"
                type="range"
                min={0}
                max={verbosityLevels.length - 1}
                step={1}
                value={verbosityLevels.indexOf(verbosity)}
                aria-valuetext={verbosity}
                onChange={(event) => changeSearch({ verbosity: verbosityLevels[Number(event.currentTarget.value)] })}
              />
              <div aria-hidden className="mt-1 flex justify-between text-xs text-fd-muted-foreground">
                {verbosityLevels.map((level) => <span key={level}>{level}</span>)}
              </div>
            </div>
            <div>
              <label htmlFor={domainId} className="text-sm font-semibold">Example domain</label>
              <select
                id={domainId}
                className={`mt-2 block w-full rounded-md border bg-fd-background px-3 py-2 text-sm ${focus}`}
                value={domain}
                onChange={(event) => changeSearch({ domain: event.currentTarget.value as Domain })}
              >
                {Object.entries(domains).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </div>
          </div>

          <nav aria-labelledby="feature-index-heading" className="mb-12">
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
              <h2 id="feature-index-heading" className="text-lg font-semibold">Feature index</h2>
              <a href="#walkthrough" className={`rounded-sm text-sm text-fd-muted-foreground underline underline-offset-4 hover:text-fd-primary ${focus}`}>
                Jump to walkthrough
              </a>
            </div>
            <ul className="mt-3 grid gap-x-6 sm:grid-cols-2">
              {guide.sections.map((section) => (
                <li key={section.id} className="border-t">
                  <a
                    href={`#${section.id}`}
                    className={`group flex h-full gap-2 rounded-sm py-3 hover:text-fd-primary ${focus}`}
                  >
                    <ArrowDown aria-hidden className="mt-1 size-4 shrink-0 text-fd-muted-foreground" />
                    <span>
                      <span className="block text-sm font-semibold group-hover:underline">{section.title}</span>
                      <span className="mt-0.5 block text-sm text-fd-muted-foreground">{section.index}</span>
                    </span>
                  </a>
                </li>
              ))}
            </ul>
          </nav>

          <section aria-labelledby="walkthrough" className="guide-section mb-12">
            <h2 id="walkthrough" className="scroll-mt-20 text-2xl font-semibold tracking-tight">Walkthrough</h2>
            <GuideProse {...walkthrough} verbosity={verbosity} />
            <GuideProbe key={domain} probe={walkthrough.probe} verbosity={verbosity} />
          </section>

          {guide.sections.map((section) => (
            <section key={section.id} aria-labelledby={section.id} className="guide-section mb-12 border-t pt-8">
              <h2 id={section.id} className="scroll-mt-20 text-2xl font-semibold tracking-tight">{section.title}</h2>
              <GuideProse {...section} verbosity={verbosity} />
              <GuideProbe probe={section.probe} verbosity={verbosity} />
              {section.reference && (
                <p className="mt-4 text-sm">
                  <a className={`font-medium text-fd-muted-foreground underline underline-offset-4 hover:text-fd-primary ${focus}`} href={`/docs/${section.reference.path}`}>
                    {section.reference.label} in the reference
                  </a>
                </p>
              )}
            </section>
          ))}
        </article>

        <nav aria-label="Previous and next guide" className="flex flex-wrap justify-between gap-4 border-t pt-6">
          {previous ? (
            <ChapterLink chapter={previous.slug} search={search} className={`inline-flex items-center gap-2 font-medium hover:underline ${focus}`}>
              <ArrowLeft aria-hidden className="size-4" /> {previous.title}
            </ChapterLink>
          ) : <span />}
          {next && (
            <ChapterLink chapter={next.slug} search={search} className={`inline-flex items-center gap-2 font-medium hover:underline ${focus}`}>
              {next.title} <ArrowRight aria-hidden className="size-4" />
            </ChapterLink>
          )}
        </nav>
      </div>
    </HomeLayout>
  );
}
