import { BellIcon, CheckIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { type Notification, announceNotificationsChanged, notificationsApi } from '@/modules/notifications/notificationsApi';
import { notificationHref } from '@/modules/notifications/notificationsModel';
import { KindIcon, useCreatedAt, useNotificationText } from '@/modules/notifications/notificationsUi';
import { NOTIFICATIONS_PATHS } from '@/modules/notifications/paths';
import { useUnreadCount } from '@/modules/notifications/useUnreadCount';
import { todayApi } from './todayApi';
import { CardRow, CountChip, TodayCard, linkClasses } from './todayUi';
import { useTodayTranslation } from './useTodayTranslation';

/**
 * The bell's notifications on the board (T-0140 D4 / T-0141, UAT L8): ONE source of alerts, so the card
 * and the bell never disagree. Unread first, newest first; "mark as read" per row; the unread number is the
 * bell's own count (`GET /v1/me/notifications/unread-count`), the loaded rows' count until it answers.
 */
export function AlertsCard({ refreshKey, className }: { refreshKey: number; className?: string }) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const text = useNotificationText();
  const createdAt = useCreatedAt();
  const bellCount = useUnreadCount();
  const { state, reload, setData } = useApiLoad(() => todayApi.notifications(client), [client, refreshKey]);
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const managesCustody = can(PERMISSION.custodyAssignmentManage);
  const readsLeave = can(PERMISSION.leaveRead) && can(PERMISSION.employeeRead);

  async function markRead(n: Notification) {
    if (state.status !== 'ready') return;
    setBusy(n.id);
    setFailure(null);
    const outcome = await callApi(() => notificationsApi.markRead(client, n.id));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const taken = setData({ ...state.data, items: state.data.items.map((item) => (item.id === n.id ? { ...item, read: true } : item)) });
    // The board was refreshed meanwhile: what it read may be from before this save.
    if (!taken) reload();
    announceNotificationsChanged();
  }

  return (
    <TodayCard
      id="alerts"
      title={t('alerts.title')}
      icon={BellIcon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => {
        const unread = typeof bellCount === 'number' ? bellCount : d.items.filter((item) => !item.read).length;
        return <CountChip tone={unread ? 'warning' : 'muted'}>{t('alerts.unread', { n: unread })}</CountChip>;
      }}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('alerts.empty')}
    >
      {(d) => (
        <>
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <ul aria-label={t('alerts.title')} className="flex flex-col divide-y divide-border">
            {d.items.map((n) => {
              const sentence = text(n);
              const href = notificationHref(n, { managesCustody, readsLeave }) ?? NOTIFICATIONS_PATHS.list;
              const unread = !n.read;
              return (
                <CardRow
                  key={n.id}
                  aside={
                    unread ? (
                      <Button size="sm" variant="outline" disabled={busy === n.id} onClick={() => void markRead(n)}>
                        <CheckIcon aria-hidden="true" />
                        {t('alerts.markRead')}
                        <span className="sr-only">: {sentence}</span>
                      </Button>
                    ) : null
                  }
                >
                  <span className={cn('flex items-start gap-2 text-sm', unread ? 'font-semibold' : 'text-muted-foreground')}>
                    <KindIcon kind={n.kind} className="mt-0.5 shrink-0 text-muted-foreground" />
                    <Link href={href} className={linkClasses}>
                      {sentence}
                    </Link>
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {createdAt(n)}
                    {unread ? null : <> · {t('alerts.readMark')}</>}
                  </span>
                </CardRow>
              );
            })}
          </ul>
          <div>
            <Link href={NOTIFICATIONS_PATHS.list} className={cn(linkClasses, 'text-sm')}>
              {t('alerts.viewAll')}
            </Link>
          </div>
        </>
      )}
    </TodayCard>
  );
}
