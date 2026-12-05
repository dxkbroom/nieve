import { pageSchema } from 'fumadocs-core/source/schema';
import { llms, loader } from 'fumadocs-core/source';
import { defineDocs } from 'fumadocs-mdx/macro';
import { z } from 'zod';
import { docsRoute } from './shared';

export const docs = defineDocs({
  dir: 'content/docs',
  docs: {
    async: true,
    postprocess: {
      includeProcessedMarkdown: true,
    },
    schema: pageSchema.extend({
      id: z.string(),
      aliases: z.array(z.string()).default([]),
    }),
  },
});

export const source = loader({
  source: docs.toFumadocsSource(),
  baseUrl: docsRoute,
});

export const guides = defineDocs({
  dir: 'content/guides',
  docs: { async: true },
});

export const guideSource = loader({
  source: guides.toFumadocsSource(),
  baseUrl: '/guides/control-flow',
});

export const docsLlms = llms(source, {
  renderPage: async (page) => `# ${page.data.title} (${page.url})

${await page.data.getText('processed')}`,
});
