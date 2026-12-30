import catalog from '@generated/mdx.json';
import { pageSchema } from 'fumadocs-core/source/schema';
import { llms, loader } from 'fumadocs-core/source';
import { defineDocs } from 'fumadocs-mdx/macro';
import { z } from 'zod';
import { docsRoute } from './shared';

// Keep site-only components out of copy, Markdown and LLM exports.
export function referenceMarkdown(path: string, audience: 'agent' | 'human') {
  return catalog.find(page => 'std/' + page.path === path)?.blocks
    .filter(block => block.audience === 'shared' || block.audience === audience)
    .map(block => block.markdown)
    .join('\n\n');
}

export const docs = defineDocs({
  dir: 'content/reference',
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

export const agentDocs = defineDocs({
  dir: 'content/agent',
  docs: { async: true },
});

export const source = loader({
  source: docs.toFumadocsSource(),
  baseUrl: docsRoute,
});

export const docsLlms = llms(source, {
  renderPage: async (page) => `# ${page.data.title} (${page.url})

${referenceMarkdown(page.path, 'human') ?? await page.data.getText('processed')}`,
});
