import { Suspense, lazy } from 'react';
import { cn } from '@/lib/utils';

// The top-bar menus and the mobile drawer bring the Radix overlays (menu, dialog, focus trap, scroll lock) and
// floating-ui: ~60 kB that the first screen does not need to paint. They load right after the start-up JS, in
// parallel with the page's own chunk, instead of inside it (start-up budget: scripts/check-bundle-budget.js).
const LazyMobileNav = lazy(() => import('./MobileNav').then((module) => ({ default: module.MobileNav })));
const LazyNotificationBell = lazy(() =>
  import('@/modules/notifications/NotificationBell').then((module) => ({ default: module.NotificationBell })),
);
const LazyLanguageSwitcher = lazy(() =>
  import('@/components/common/LanguageSwitcher').then((module) => ({ default: module.LanguageSwitcher })),
);
const LazyAccountMenu = lazy(() => import('@/modules/auth/AccountMenu').then((module) => ({ default: module.AccountMenu })));

/** Holds a control's place (one icon button) while its code loads: nothing to read or press yet. */
export function ControlPlaceholder({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      data-slot="control-placeholder"
      className={cn('inline-block size-(--control-height) shrink-0', className)}
    />
  );
}

export function MobileNav({ currentPath }: { currentPath: string }) {
  return (
    <Suspense fallback={<ControlPlaceholder className="md:hidden" />}>
      <LazyMobileNav currentPath={currentPath} />
    </Suspense>
  );
}

export function NotificationBell() {
  return (
    <Suspense fallback={<ControlPlaceholder />}>
      <LazyNotificationBell />
    </Suspense>
  );
}

export function LanguageSwitcher() {
  return (
    <Suspense fallback={<ControlPlaceholder />}>
      <LazyLanguageSwitcher />
    </Suspense>
  );
}

export function AccountMenu() {
  return (
    <Suspense fallback={<ControlPlaceholder />}>
      <LazyAccountMenu />
    </Suspense>
  );
}
