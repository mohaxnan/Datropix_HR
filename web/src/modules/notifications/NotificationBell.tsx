import { BellIcon } from 'lucide-react';
import { Suspense, lazy, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useUnreadCount } from './useUnreadCount';

// The list, its strings and the sentence rules load only when the menu first opens (the shell bundle
// carries just the button and the count poller).
const NotificationsDropdown = lazy(() =>
  import('./NotificationsDropdown').then((module) => ({ default: module.NotificationsDropdown })),
);

/** "9+" past nine: the badge stays one size; the exact number is in the accessible name. */
export function badgeText(count: number): string {
  return count > 9 ? '9+' : String(count);
}

/**
 * Top-bar bell: the unread count (polled, see `useUnreadCount`) and, on open, the latest notifications
 * with "mark all read" and a link to `/notifications`. The accessible name holds the visible number.
 */
export function NotificationBell() {
  const { t } = useTranslation();
  const count = useUnreadCount();
  const [open, setOpen] = useState(false);
  // No permission to read own notifications (403): no bell at all, rather than a broken one.
  if (count === 'forbidden') return null;
  const label = count ? t('notifications.bellWithCount', { n: count }) : t('notifications.bell');

  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon" aria-label={label} className="relative">
          <BellIcon aria-hidden="true" />
          {count ? (
            <span
              aria-hidden="true"
              className="absolute -top-0.5 -end-0.5 flex h-5 min-w-5 items-center justify-center rounded-full bg-primary px-1 text-xs font-semibold text-primary-foreground"
            >
              {badgeText(count)}
            </span>
          ) : null}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        collisionPadding={8}
        className="w-96 max-w-(--radix-dropdown-menu-content-available-width) p-0"
      >
        <Suspense fallback={<LoadingState lines={3} label={t('notifications.loading')} className="p-3" />}>
          <NotificationsDropdown onNavigate={() => setOpen(false)} />
        </Suspense>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
