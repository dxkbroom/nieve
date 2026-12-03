import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { tanstackStart } from '@tanstack/react-start/plugin/vite';
import { defineConfig } from 'vite';
import tailwindcss from '@tailwindcss/vite';
import { fumadocsMdx } from 'fumadocs-mdx/vite';
import { nitro } from 'nitro/vite';

const root = fileURLToPath(new URL('.', import.meta.url));
const repo = fileURLToPath(new URL('..', import.meta.url));

export default defineConfig({
  server: {
    port: 3000,
    fs: {
      allow: [root, repo],
    },
  },
  plugins: [
    fumadocsMdx(),
    tailwindcss(),
    tanstackStart(),
    react(),
    nitro({
      preset: 'node-server',
    }),
  ],
  resolve: {
    tsconfigPaths: true,
    preserveSymlinks: true,
    alias: {
      tslib: 'tslib/tslib.es6.js',
    },
  },
});
