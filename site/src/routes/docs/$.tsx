import { createFileRoute, notFound, redirect } from '@tanstack/react-router';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { createServerFn } from '@tanstack/react-start';
import { Tab, Tabs } from 'fumadocs-ui/components/tabs';
import { agentDocs, docs, source } from '@/lib/source';
import {
  DocsBody,
  DocsDescription,
  DocsPage,
  DocsTitle,
  MarkdownCopyButton,
  ViewOptionsPopover,
} from 'fumadocs-ui/layouts/docs/page';
import { baseOptions } from '@/lib/layout.shared';
import { getPageImageUrl, gitConfig } from '@/lib/shared';
import { useFumadocsLoader } from 'fumadocs-core/source/client';
import { Suspense, use, useState } from 'react';
import { relativeMarkdownLink } from '@/components/relative-link';
import { getMDXComponents } from '@/components/mdx';

export const Route = createFileRoute('/docs/$')({
  component: Page,
  loader: async ({ params }) => {
    const slugs = params._splat?.split('/').filter(Boolean) ?? [];
    if (slugs.length === 0) {
      throw redirect({
        to: '/docs/$',
        params: { _splat: 'syntax/function' },
      });
    }
    const data = await serverLoader({ data: slugs });
    await docs.getPage(data.path)?.preload();
    return data;
  },
  head: ({ loaderData }) => ({
    meta: loaderData
      ? [
          { title: `${loaderData.title} | Nieve Reference` },
          { name: 'description', content: loaderData.description },
          { property: 'og:image', content: loaderData.imageUrl },
        ]
      : [],
  }),
});

const serverLoader = createServerFn({
  method: 'GET',
})
  .validator((slugs: string[]) => slugs)
  .handler(async ({ data: slugs }) => {
    const page = source.getPage(slugs);
    if (!page) throw notFound();

    return {
      path: page.path,
      slugs,
      title: page.data.title,
      description: page.data.description ?? '',
      markdownUrl: `${page.url}.md`,
      imageUrl: getPageImageUrl(page).url,
      pageTree: await source.serializePageTree(source.getPageTree()),
    };
  });

function Content({
  path,
  markdownUrl,
  slugs,
}: {
  path: string;
  markdownUrl: string;
  slugs: string[];
}) {
  const [agent, setAgent] = useState(false);
  const [locations, setLocations] = useState(false);
  const alternate = agentDocs.getPage(path);
  const page = agent && alternate ? alternate : docs.getPage(path);
  const exportUrl = alternate && agent ? markdownUrl + '?audience=agent' : markdownUrl;
  const file = alternate ? path.replace(/^std\//, 'mdx/') : 'reference/' + path;
  const githubUrl = `https://github.com/${gitConfig.user}/${gitConfig.repo}/blob/${gitConfig.branch}/docs/${encodeURI(file)}`;
  if (!page) throw new Error(`unknown page: ${path}`);

  const { toc } = use(page.load());
  const MDX = page.body;

  return (
    <DocsPage toc={toc}>
      <DocsTitle>{page.title}</DocsTitle>
      <DocsDescription>{page.description}</DocsDescription>
      <div className="flex flex-wrap gap-3 items-center border-b -mt-4 pb-6">
        {alternate && (
          <>
            <button className="cursor-pointer text-sm underline" aria-pressed={agent} onClick={() => setAgent(!agent)}>
              {agent ? 'Read human version' : 'Read agent version'}
            </button>
            <label className="text-sm">
              <input type="checkbox" checked={locations} onChange={e => setLocations(e.target.checked)} /> Source lines
            </label>
          </>
        )}
        <MarkdownCopyButton key={exportUrl} markdownUrl={exportUrl} />
        <ViewOptionsPopover markdownUrl={exportUrl} githubUrl={githubUrl} />
      </div>
      <DocsBody>
        <MDX
          components={getMDXComponents({
            Tab,
            Tabs,
            SourceLine: ({ line }: { line: number }) => locations
              ? <a className="text-xs" href={githubUrl + '#L' + line}>{file}:{line}</a>
              : null,
            a: relativeMarkdownLink(slugs),
          })}
        />
      </DocsBody>
    </DocsPage>
  );
}

function Page() {
  const { path, pageTree, markdownUrl, slugs } = useFumadocsLoader(Route.useLoaderData());

  return (
    <DocsLayout {...baseOptions()} tree={pageTree}>
      <Suspense>
        <Content key={path} path={path} markdownUrl={markdownUrl} slugs={slugs} />
      </Suspense>
    </DocsLayout>
  );
}
