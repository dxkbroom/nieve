import { defineConfig } from 'astro/config';
import solid from '@astrojs/solid-js';
import starlight from '@astrojs/starlight';

export default defineConfig({
  site: process.env.SITE_URL,
  server: { port: 3000 },
  publicDir: './.generated/public',
  redirects: { '/docs': '/docs/syntax/overview/' },
  integrations: [
    solid(),
    starlight({
      title: 'Nieve',
      expressiveCode: false,
      customCss: ['./src/styles/site.css'],
      components: {
        Head: './src/components/Head.astro',
        MarkdownContent: './src/components/Content.astro',
        PageTitle: './src/components/Title.astro',
      },
      sidebar: [
        { label: 'Syntax', items: [{ autogenerate: { directory: 'docs/syntax' } }] },
        { label: 'Standard library', items: [{ autogenerate: { directory: 'docs/std' } }] },
        { label: 'Diagnostics', slug: 'docs/diagnostics' },
        { label: 'Host operations', slug: 'docs/host-operations' },
        { label: 'Language server', items: [{ autogenerate: { directory: 'docs/lsp' } }] },
      ],
    }),
  ],
});
