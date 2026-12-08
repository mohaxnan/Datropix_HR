import { Suspense, lazy } from 'react';
import { LoadingState } from '@/components/states';
import { AppShell } from './layout/AppShell';

// Each module page is its own chunk (with its heavy deps, e.g. Motion), keeping the shell bundle small.
const HomePage = lazy(() => import('@/modules/home/HomePage').then((module) => ({ default: module.HomePage })));

export function App() {
  return (
    <AppShell>
      <Suspense fallback={<LoadingState />}>
        <HomePage />
      </Suspense>
    </AppShell>
  );
}
