import { defineConfig } from 'fumadocs-mdx/config';
import { referenceMarkup } from './src/lib/reference-markup';

export default defineConfig({
  mdxOptions: {
    rehypeCodeOptions: false,
    rehypePlugins: [referenceMarkup],
  },
});
