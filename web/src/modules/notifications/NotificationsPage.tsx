import { BellOffIcon, CheckCheckIcon, CheckIcon, MailIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { usePaged } from '@/modules/approvals/usePaged';
import { type Notification, announceNotificationsChanged, notificationsApi } from './notificationsApi';
import { EMAIL_MANAGE } from './emailApi';
import { notificationHref } from './notificationsModel';
import { KindIcon, NotificationMessage, useCreatedAt, useNotificationText } from './notificationsUi';
import { NOTIFICATIONS_PATHS, readUnreadFilter } from './paths';
import { useNotificationsTranslation } from './useNotificationsTranslation';

const linkClasses = 'rounded-input outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/**
 * `/notifications` — the signed-in user's own notifications, unread first then newest, cursor-paged.
 * Filter all / unread (kept in the URL), mark one read, mark all read. Opening one marks it read.
 * Needs no permission (the API returns only the caller's rows).
 */
export function NotificationsPage() {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const text = useNotificationText();
  const createdAt = useCreatedAt();
  const unreadOnly = readUnreadFilter(useLocationSearch());
  const paged = usePaged(
    (cursor) => notificationsApi.list(client, { unreadOnly, ...(cursor ? { cursor } : {}) }),
    [client, unreadOnly],
  );
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const managesCustody = can(PERMISSION.custodyAssignmentManage);
  const readsLeave = can(PERMISSION.leaveRead) && can(PERMISSION.employeeRead);
  const managesEmail = can(EMAIL_MANAGE);

  const markLocal = (ids: Set<string> | 'all') =>
    paged.update((items) => items.map((item) => (ids === 'all' || ids.has(item.id) ? { ...item, read: true } : item)));

  async function markRead(n: Notification) {
    setBusy(n.id);
    setFailure(null);
    const outcome = await callApi(() => notificationsApi.markRead(client, n.id));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    markLocal(new Set([n.id]));
    setAnnouncement(t('item.marked'));
    announceNotificationsChanged();
  }

  async function markAll() {
    setBusy('all');
    setFailure(null);
    const outcome = await callApi(() => notificationsApi.markAllRead(client));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    markLocal('all');
    setAnnouncement(t('page.allMarked'));
    announceNotificationsChanged();
  }

  function opened(n: Notification) {
    if (n.read) return;
    markLocal(new Set([n.id]));
    void callApi(() => notificationsApi.markRead(client, n.id)).then(() => announceNotificationsChanged());
  }

  const anyUnread = paged.items.some((item) => !item.read);
  const filters = (
    <div role="group" aria-label={t('page.filterLabel')} className="mb-4 flex flex-wrap gap-2">
      {([false, true] as const).map((only) => (
        <Button
          key={String(only)}
          size="sm"
          variant={only === unreadOnly ? 'default' : 'outline'}
          aria-pressed={only === unreadOnly}
          onClick={() => navigate(only ? `${NOTIFICATIONS_PATHS.list}?unread=1` : NOTIFICATIONS_PATHS.list, { replace: true })}
        >
          {only ? t('page.unread') : t('page.all')}
        </Button>
      ))}
    </div>
  );

  let body;
  if (paged.state.status === 'loading') body = <LoadingState lines={6} />;
  else if (paged.state.status === 'failed') body = <ApiFailureState failure={paged.state.failure} onRetry={paged.reload} />;
  else if (paged.items.length === 0) {
    body = unreadOnly ? (
      <EmptyState icon={CheckCheckIcon} title={t('page.emptyUnreadTitle')} description={t('page.emptyUnread')} />
    ) : (
      <EmptyState icon={BellOffIcon} title={t('page.emptyTitle')} description={t('page.empty')} />
    );
  } else {
    body = (
      <>
        <ul aria-label={t('page.listLabel')} className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
          {paged.items.map((n) => {
            const sentence = text(n);
            const href = notificationHref(n, { managesCustody, readsLeave, managesEmail });
            return (
              <li key={n.id} className={cn('flex flex-col gap-3 p-4 sm:flex-row sm:items-start', n.read ? null : 'bg-accent/40')}>
                <div className="flex min-w-0 flex-1 items-start gap-3">
                  <KindIcon kind={n.kind} className="mt-0.5 size-5 shrink-0 text-muted-foreground" />
                  <div className="flex min-w-0 flex-col gap-1">
                    <p className={cn('text-sm', n.read ? 'text-muted-foreground' : 'font-semibold')}>
                      {n.read ? null : <span className="sr-only">{t('item.unreadMark')}: </span>}
                      {href ? (
                        <Link href={href} className={linkClasses} onClick={() => opened(n)}>
                          {sentence}
                        </Link>
                      ) : (
                        sentence
                      )}
                    </p>
                    <NotificationMessage n={n} />
                    <p className="text-xs text-muted-foreground">{createdAt(n)}</p>
                  </div>
                </div>
                {n.read ? null : (
                  <Button
                    size="sm"
                    variant="outline"
                    className="self-start"
                    disabled={busy !== null}
                    aria-label={`${t('item.markRead')}: ${sentence}`}
                    onClick={() => void markRead(n)}
                  >
                    <CheckIcon aria-hidden="true" />
                    {t('item.markRead')}
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
        {paged.moreFailure ? (
          <div className="mt-4">
            <SaveFailureMessage failure={paged.moreFailure} />
          </div>
        ) : null}
        {paged.hasMore ? (
          <div className="mt-4 flex justify-center">
            <Button variant="outline" onClick={() => void paged.loadMore()} disabled={paged.loadingMore}>
              {paged.loadingMore ? t('page.loadingMore') : t('page.loadMore')}
            </Button>
          </div>
        ) : null}
      </>
    );
  }

  return (
    <>
      <PageHeader
        title={t('page.title')}
        subtitle={t('page.subtitle')}
        actions={
          <>
            {/* The person's own e-mail choices (T-0173 S5): the bell itself is never affected by them. */}
            <Link href={NOTIFICATIONS_PATHS.myEmail} className={cn(linkClasses, 'inline-flex items-center gap-1 text-sm')}>
              <MailIcon aria-hidden="true" className="size-4" />
              {t('email.me.link')}
            </Link>
            {paged.state.status === 'ready' && anyUnread ? (
              <Button variant="outline" onClick={() => void markAll()} disabled={busy !== null}>
                <CheckCheckIcon aria-hidden="true" />
                {t('page.markAllRead')}
              </Button>
            ) : null}
          </>
        }
      />
      <p role="status" className="sr-only">
        {announcement}
      </p>
      {filters}
      {failure ? (
        <div className="mb-4">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
      {body}
    </>
  );
}
