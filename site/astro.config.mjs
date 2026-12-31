import { defineConfig } from 'astro/config';
import { readFileSync } from 'node:fs';
import solid from '@astrojs/solid-js';
import starlight from '@astrojs/starlight';

const file = new URL('./.generated/navigation.json', import.meta.url);
const library = JSON.parse(readFileSync(file, 'utf8'))[0];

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
        PageFrame: './src/components/PageFrame.astro',
        Sidebar: './src/components/Sidebar.astro',
        Pagination: './src/components/Pagination.astro',
        Head: './src/components/Head.astro',
        MarkdownContent: './src/components/Content.astro',
        PageTitle: './src/components/Title.astro',
      },
      sidebar: [
        { label: 'Syntax', collapsed: true, items: [{ autogenerate: { directory: 'docs/syntax' } }] },
        { label: 'Standard library', items: library.items },
        { label: 'Diagnostics', slug: 'docs/diagnostics' },
        { label: 'Host operations', slug: 'docs/host-operations' },
        { label: 'Language server', collapsed: true, items: [{ autogenerate: { directory: 'docs/lsp' } }] },
      ],
    }),
  ],
});
