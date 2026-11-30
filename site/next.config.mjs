import { fileURLToPath } from 'node:url';
import { createMDX } from 'fumadocs-mdx/next';

export default createMDX()({
  reactStrictMode: true,
  turbopack: {
    root: fileURLToPath(new URL('..', import.meta.url)),
  },
});
