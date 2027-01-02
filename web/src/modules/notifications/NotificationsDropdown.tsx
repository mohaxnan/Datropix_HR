import { CheckCheckIcon, RotateCwIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { DropdownMenuItem, DropdownMenuSeparator } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { DROPDOWN_SIZE, type Notification, announceNotificationsChanged, notificationsApi } from './notificationsApi';
import { EMAIL_MANAGE } from './emailApi';
import { notificationHref } from './notificationsModel';
import { KindIcon, NotificationMessage, useCreatedAt, useNotificationText } from './notificationsUi';
import { NOTIFICATIONS_PATHS } from './paths';
import { useNotificationsTranslation } from './useNotificationsTranslation';

/**
 * The bell's menu (its own chunk): the latest notifications, unread first. Choosing one marks it read
 * and opens its screen; "mark all read" and "view all" sit at the bottom. Loads each time the menu opens.
 */
export function NotificationsDropdown({ onNavigate }: { onNavigate: () => void }) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const text = useNotificationText();
  const createdAt = useCreatedAt();
  const { state, reload, setData } = useApiLoad(() => notificationsApi.list(client, { limit: DROPDOWN_SIZE }), [client]);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const managesCustody = can(PERMISSION.custodyAssignmentManage);
  const readsLeave = can(PERMISSION.leaveRead) && can(PERMISSION.employeeRead);
  const managesEmail = can(EMAIL_MANAGE);

  function open(n: Notification) {
    if (!n.read) {
      // Fire and forget: the screen opens at once; the bell recounts when the call is done.
      void callApi(() => notificationsApi.markRead(client, n.id)).then(() => announceNotificationsChanged());
    }
    const href = notificationHref(n, { managesCustody, readsLeave, managesEmail });
    onNavigate();
    navigate(href ?? NOTIFICATIONS_PATHS.list);
  }

  async function markAll() {
    if (state.status !== 'ready') return;
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => notificationsApi.markAllRead(client));
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    setData({ ...state.data, items: state.data.items.map((item) => ({ ...item, read: true })) });
    announceNotificationsChanged();
  }

  const header = <p className="px-3 pt-3 pb-1 text-sm font-semibold">{t('dropdown.title')}</p>;

  if (state.status === 'loading') {
    return (
      <div className="flex flex-col gap-2 p-3" role="status" aria-busy="true">
        <span className="text-sm text-muted-foreground">{t('page.loadingMore')}</span>
      </div>
    );
  }
  if (state.status === 'failed') {
    return (
      <div className="flex flex-col gap-2 p-3">
        {header}
        <InlineMessage tone="danger" role="alert">
          <p>{t('dropdown.failed')}</p>
        </InlineMessage>
        <DropdownMenuItem
          onSelect={(event) => {
            event.preventDefault();
            reload();
          }}
        >
          <RotateCwIcon aria-hidden="true" />
          {t('dropdown.retry')}
        </DropdownMenuItem>
      </div>
    );
  }

  const items = state.data.items;
  const anyUnread = items.some((item) => !item.read);
  return (
    <div className="flex flex-col">
      {header}
      {items.length === 0 ? (
        <p className="px-3 py-4 text-sm text-muted-foreground">{t('dropdown.empty')}</p>
      ) : (
        items.map((n) => {
          const sentence = text(n);
          return (
            <DropdownMenuItem
              key={n.id}
              onSelect={() => open(n)}
              className="mx-1 items-start gap-3 px-2 py-2"
            >
              <KindIcon kind={n.kind} className="mt-0.5 text-muted-foreground" />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className={cn('text-sm whitespace-normal', n.read ? 'text-muted-foreground' : 'font-semibold')}>
                  {!n.read ? <span className="sr-only">{t('item.unreadMark')}: </span> : null}
                  {sentence}
                </span>
                <NotificationMessage n={n} className="line-clamp-2" />
                <span className="text-xs text-muted-foreground">{createdAt(n)}</span>
              </span>
              {!n.read ? <span aria-hidden="true" className="mt-1.5 size-2 shrink-0 rounded-full bg-primary" /> : null}
            </DropdownMenuItem>
          );
        })
      )}
      {failure ? (
        <div className="px-3 pt-2">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
      <DropdownMenuSeparator className="mx-0" />
      <div className="flex flex-wrap items-center justify-between gap-2 px-2 pb-2">
        {anyUnread ? (
          <DropdownMenuItem
            disabled={busy}
            onSelect={(event) => {
              // Stay open: the list turns read in place.
              event.preventDefault();
              void markAll();
            }}
          >
            <CheckCheckIcon aria-hidden="true" />
            {t('page.markAllRead')}
          </DropdownMenuItem>
        ) : (
          <span />
        )}
        <DropdownMenuItem asChild>
          <Link href={NOTIFICATIONS_PATHS.list} onClick={onNavigate} className="text-primary">
            {t('dropdown.viewAll')}
          </Link>
        </DropdownMenuItem>
      </div>
    </div>
  );
}
