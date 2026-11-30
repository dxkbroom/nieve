import { pageSchema } from 'fumadocs-core/source/schema';
import { defineConfig, defineDocs } from 'fumadocs-mdx/config';
import { z } from 'zod';
import { referenceMarkup } from './lib/reference-markup';

export const docs = defineDocs({
  dir: '../docs/reference',
  docs: {
    schema: pageSchema.extend({
      id: z.string(),
      aliases: z.array(z.string()).default([]),
    }),
  },
});

export default defineConfig({
  mdxOptions: {
    rehypeCodeOptions: false,
    rehypePlugins: [referenceMarkup],
  },
});
