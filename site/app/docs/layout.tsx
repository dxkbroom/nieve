import { source } from '@/lib/source';
import { DocsLayout } from 'fumadocs-ui/layouts/docs';

export default function Layout({ children }: LayoutProps<'/docs'>) {
  return (
    <DocsLayout
      tree={source.getPageTree()}
      nav={{ title: 'Nieve Reference', url: '/docs' }}
      githubUrl="https://github.com/dxkbroom/nieve"
    >
      {children}
    </DocsLayout>
  );
}
