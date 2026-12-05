import { Link } from '@tanstack/react-router';
import type { ComponentProps } from 'react';
import { docsRoute } from '@/lib/shared';

function resolveHref(href: string, slugs: string[]) {
  if (/^(https?:|mailto:|#)/.test(href)) return href;
  const cleaned = href.replace(/\.mdx?(?=#|$)/, '');
  if (cleaned.startsWith('/')) return cleaned;
  const base = `${docsRoute}/${slugs.slice(0, -1).join('/')}/`;
  const url = new URL(cleaned, `https://nieve.local${base}`);
  return url.pathname.replace(/\/+/g, '/') + url.hash;
}

export function relativeMarkdownLink(slugs: string[]) {
  return function RelativeMarkdownLink({
    href,
    children,
    ...props
  }: ComponentProps<'a'>) {
    if (!href || /^(https?:|mailto:|#)/.test(href)) {
      return (
        <a href={href} {...props}>
          {children}
        </a>
      );
    }
    const to = resolveHref(href, slugs);
    if (!to.startsWith(`${docsRoute}/`)) {
      return <a href={to} {...props}>{children}</a>;
    }
    const [path, hash] = to.split('#', 2);
    const splat = path.slice(docsRoute.length + 1);
    return (
      <Link to="/docs/$" params={{ _splat: splat }} hash={hash} {...props}>
        {children}
      </Link>
    );
  };
}
