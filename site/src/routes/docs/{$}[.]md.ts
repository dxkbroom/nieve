import { createFileRoute } from '@tanstack/react-router';
import { docsLlms, referenceMarkdown, source } from '@/lib/source';

export const Route = createFileRoute('/docs/{$}.md')({
  server: {
    handlers: {
      GET: async ({ request }) => {
        const url = new URL(request.url);
        if (url.searchParams.get('audience') === 'agent') {
          const page = source.getPage(url.pathname.slice('/docs/'.length, -3).split('/'));
          const body = page && referenceMarkdown(page.path, 'agent');
          if (page && body) {
            return new Response(`# ${page.data.title} (${page.url})\n\n${body}`, {
              headers: { 'Content-Type': 'text/markdown; charset=utf-8' },
            });
          }
        }
        return (await docsLlms.serve(url.pathname)) ?? new Response(null, { status: 404 });
      },
    },
  },
});
