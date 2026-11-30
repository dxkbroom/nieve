import { createFileRoute, Link } from '@tanstack/react-router';
import { HomeLayout } from 'fumadocs-ui/layouts/home';
import { baseOptions } from '@/lib/layout.shared';

export const Route = createFileRoute('/')({
  component: Home,
});

function Home() {
  return (
    <HomeLayout {...baseOptions()}>
      <div className="flex flex-1 flex-col justify-center px-4 py-8 text-center">
        <h1 className="mb-4 text-xl font-medium">Nieve Reference</h1>
        <p className="mb-6 text-fd-muted-foreground">
          Shared language and editor docs for the CLI, Neovim, and this site.
        </p>
        <Link
          to="/docs/$"
          params={{ _splat: 'syntax/function' }}
          className="mx-auto rounded-lg bg-fd-primary px-3 py-2 text-sm font-medium text-fd-primary-foreground"
        >
          Open docs
        </Link>
      </div>
    </HomeLayout>
  );
}
