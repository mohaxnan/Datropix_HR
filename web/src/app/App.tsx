import { type ComponentType, Suspense, lazy } from 'react';
import { LoadingState } from '@/components/states';
import { AppShell } from './layout/AppShell';
import { usePathname } from './router';

// Each module page is its own chunk (with its heavy deps, e.g. Motion), keeping the shell bundle small.
const HomePage = lazy(() => import('@/modules/home/HomePage').then((module) => ({ default: module.HomePage })));
const CompanyPage = lazy(() =>
  import('@/modules/company/CompanyPage').then((module) => ({ default: module.CompanyPage })),
);
const SettingsPage = lazy(() =>
  import('@/modules/settings/SettingsPage').then((module) => ({ default: module.SettingsPage })),
);
const AuditPage = lazy(() => import('@/modules/audit/AuditPage').then((module) => ({ default: module.AuditPage })));
const NotFoundPage = lazy(() =>
  import('@/modules/home/NotFoundPage').then((module) => ({ default: module.NotFoundPage })),
);

/** Path → page. Admin pages: ux/02-company-admin.md (users + roles come with T-0096 part B). */
export const ROUTES: Readonly<Record<string, ComponentType>> = {
  '/': HomePage,
  '/admin/company': CompanyPage,
  '/admin/settings': SettingsPage,
  '/admin/audit': AuditPage,
};

/** A trailing slash reaches the same page (`/admin/company/` → `/admin/company`). */
export function routeFor(pathname: string): ComponentType {
  const path = pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname;
  return ROUTES[path] ?? NotFoundPage;
}

export function App() {
  const pathname = usePathname();
  const Page = routeFor(pathname);
  return (
    <AppShell currentPath={pathname}>
      <Suspense fallback={<LoadingState />}>
        {/* key: a new page starts with fresh state */}
        <Page key={pathname} />
      </Suspense>
    </AppShell>
  );
}
