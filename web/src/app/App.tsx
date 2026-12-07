import { Suspense, lazy } from 'react';
import { useTranslation } from 'react-i18next';
import { AppShell } from './layout/AppShell';

// Each module page is its own chunk (with its heavy deps, e.g. Motion), keeping the shell bundle small.
const HomePage = lazy(() => import('@/modules/home/HomePage').then((module) => ({ default: module.HomePage })));

/**
 * Minimal, accessible placeholder while a page chunk loads. The designed loading skeleton is a shared
 * component from its own card; this only announces the state.
 */
function PageLoading() {
  const { t } = useTranslation();
  return (
    <div role="status" aria-live="polite">
      <span className="sr-only">{t('app.loading')}</span>
    </div>
  );
}

export function App() {
  return (
    <AppShell>
      <Suspense fallback={<PageLoading />}>
        <HomePage />
      </Suspense>
    </AppShell>
  );
}
