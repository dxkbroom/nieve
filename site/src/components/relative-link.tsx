import { Link } from '@tanstack/react-router';
import type { ComponentProps } from 'react';
import { docsRoute } from '@/lib/shared';

function resolveHref(href: string, slugs: string[]) {
  if (/^(https?:|mailto:|#)/.test(href)) return href;
  const cleaned = href.replace(/\.mdx?(?=#|$)/, '');
  if (cleaned.startsWith('/')) return cleaned;
  const base = `${docsRoute}/${slugs.slice(0, -1).join('/')}/`;
  const url = new URL(cleaned, `https://nieve.local${base}`);
  return url.pathname.replace(/\/+/g, '/');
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
    const splat = to.startsWith(`${docsRoute}/`)
      ? to.slice(docsRoute.length + 1)
      : to.replace(/^\//, '');
    const { href: _href, ...rest } = props;
    return (
      <Link to="/docs/$" params={{ _splat: splat }} {...rest}>
        {children}
      </Link>
    );
  };
}
