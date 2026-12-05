import { createFileRoute, notFound, redirect } from '@tanstack/react-router';
import { createServerFn } from '@tanstack/react-start';
import { useFumadocsLoader } from 'fumadocs-core/source/client';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';
import { DocsBody, DocsDescription, DocsPage, DocsTitle } from 'fumadocs-ui/layouts/docs/page';
import { Suspense, use } from 'react';
import { getMDXComponents } from '@/components/mdx';
import { baseOptions } from '@/lib/layout.shared';
import { guides, guideSource } from '@/lib/source';

const loadGuide = createServerFn({ method: 'GET' })
  .validator((slugs: string[]) => slugs)
  .handler(async ({ data: slugs }) => {
    const page = guideSource.getPage(slugs);
    if (!page) throw notFound();

    return {
      path: page.path,
      title: page.data.title,
      description: page.data.description,
      tree: await guideSource.serializePageTree(guideSource.getPageTree()),
    };
  });

export const Route = createFileRoute('/guides/control-flow/$')({
  component: GuidePage,
  loader: async ({ params }) => {
    const slugs = params._splat?.split('/').filter(Boolean) ?? [];
    if (slugs.length === 0) {
      throw redirect({ to: '/guides/control-flow/$', params: { _splat: 'matching' } });
    }
    const guide = await loadGuide({ data: slugs });
    await guides.getPage(guide.path)?.preload();
    return guide;
  },
  head: ({ loaderData }) => ({
    meta: loaderData ? [
      { title: `${loaderData.title} | Nieve Guides` },
      { name: 'description', content: loaderData.description },
    ] : [],
  }),
});

function GuideContent({ path }: { path: string }) {
  const guide = guides.getPage(path);
  if (!guide) throw notFound();

  const { toc } = use(guide.load());
  const MDX = guide.body;
  return (
    <DocsPage toc={toc}>
      <DocsTitle>{guide.title}</DocsTitle>
      <DocsDescription>{guide.description}</DocsDescription>
      <DocsBody>
        <MDX components={getMDXComponents()} />
      </DocsBody>
    </DocsPage>
  );
}

function GuidePage() {
  const { path, tree } = useFumadocsLoader(Route.useLoaderData());
  return (
    <DocsLayout {...baseOptions()} tree={tree}>
      <Suspense>
        <GuideContent path={path} />
      </Suspense>
    </DocsLayout>
  );
}
