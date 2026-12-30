import { cn } from '@/lib/utils';
import { deferredControl } from './deferredControl';

// The top-bar menus and the mobile drawer bring the Radix overlays (menu, dialog, focus trap, scroll lock) and
// floating-ui: ~60 kB that the first screen does not need to paint. They load right after the start-up JS, in
// parallel with the page's own chunk, instead of inside it (start-up budget: scripts/check-bundle-budget.js).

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

export const MobileNav = deferredControl(
  () => import('./MobileNav').then((module) => module.MobileNav),
  <ControlPlaceholder className="md:hidden" />,
);

/** The first answer of the server comes later than this code. */
export const ApiStatus = deferredControl(
  () => import('@/components/common/ApiStatus').then((module) => module.ApiStatus),
  <ControlPlaceholder />,
);

export const NotificationBell = deferredControl(
  () => import('@/modules/notifications/NotificationBell').then((module) => module.NotificationBell),
  <ControlPlaceholder />,
);

export const LanguageSwitcher = deferredControl(
  () => import('@/components/common/LanguageSwitcher').then((module) => module.LanguageSwitcher),
  <ControlPlaceholder />,
);

export const AccountMenu = deferredControl(
  () => import('@/modules/auth/AccountMenu').then((module) => module.AccountMenu),
  <ControlPlaceholder />,
);
