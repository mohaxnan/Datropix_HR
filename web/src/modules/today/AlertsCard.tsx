import { BellIcon, CheckIcon, CircleAlertIcon, InfoIcon, type LucideIcon, TriangleAlertIcon, XIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { Badge, useBilingual } from '@/modules/people/peopleUi';
import { todayApi } from './todayApi';
import type { AlertSeverity, TodayAlert, TodayAlerts } from './todayContract';
import { CardRow, CountChip, TodayCard, linkClasses } from './todayUi';
import { useTodayTranslation } from './useTodayTranslation';

const SEVERITY_LOOK: Record<AlertSeverity, { tone: 'info' | 'warning' | 'danger'; icon: LucideIcon }> = {
  INFO: { tone: 'info', icon: InfoIcon },
  WARNING: { tone: 'warning', icon: TriangleAlertIcon },
  CRITICAL: { tone: 'danger', icon: CircleAlertIcon },
};

function alertHref(alert: TodayAlert): string | null {
  if (!alert.link) return null;
  return alert.link.kind === 'EMPLOYEE' ? PEOPLE_PATHS.employee(alert.link.id) : APPROVALS_PATHS.request(alert.link.id);
}

/**
 * Alerts for the current user, newest first: mark read, dismiss (leaves the board; the server keeps it
 * for the audit trail), open the linked record. Each action is one call; the list updates on success.
 */
export function AlertsCard({ refreshKey, className }: { refreshKey: number; className?: string }) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload, setData } = useApiLoad(() => todayApi.alerts(client), [client, refreshKey]);
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const [loadingMore, setLoadingMore] = useState(false);
  const listRef = useRef<HTMLUListElement>(null);

  function update(next: TodayAlerts) {
    setData(next);
  }

  async function markRead(alert: TodayAlert) {
    if (state.status !== 'ready') return;
    setBusy(alert.alert_id);
    setFailure(null);
    const outcome = await callApi(() => todayApi.markAlertRead(client, alert.alert_id));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const data = state.data;
    update({
      ...data,
      unread_count: Math.max(0, data.unread_count - (alert.read_at ? 0 : 1)),
      items: data.items.map((item) => (item.alert_id === alert.alert_id ? outcome.data : item)),
    });
  }

  async function dismiss(alert: TodayAlert) {
    if (state.status !== 'ready') return;
    setBusy(alert.alert_id);
    setFailure(null);
    const outcome = await callApi(() => todayApi.dismissAlert(client, alert.alert_id));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const data = state.data;
    update({
      ...data,
      unread_count: Math.max(0, data.unread_count - (alert.read_at ? 0 : 1)),
      items: data.items.filter((item) => item.alert_id !== alert.alert_id),
    });
    setAnnouncement(t('alerts.dismissed'));
    // The focused button is gone with its row: keep keyboard users in the list, not at the page top.
    listRef.current?.focus();
  }

  async function loadMore() {
    if (state.status !== 'ready' || !state.data.page.next_cursor) return;
    setLoadingMore(true);
    setFailure(null);
    const outcome = await callApi(() => todayApi.alerts(client, state.data.page.next_cursor ?? undefined));
    setLoadingMore(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const withId = (rows: TodayAlert[]) => rows.map((row) => ({ ...row, id: row.alert_id }));
    update({
      unread_count: outcome.data.unread_count,
      items: appendUnique(withId(state.data.items), withId(outcome.data.items)),
      page: outcome.data.page,
    });
  }

  return (
    <TodayCard
      id="alerts"
      title={t('alerts.title')}
      icon={BellIcon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => <CountChip tone={d.unread_count ? 'warning' : 'muted'}>{t('alerts.unread', { n: d.unread_count })}</CountChip>}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('alerts.empty')}
    >
      {(d) => (
        <>
          <p role="status" className="sr-only">
            {announcement}
          </p>
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <ul
            ref={listRef}
            tabIndex={-1}
            aria-label={t('alerts.title')}
            className="flex flex-col divide-y divide-border rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {d.items.map((alert) => {
              const look = SEVERITY_LOOK[alert.severity] ?? SEVERITY_LOOK.INFO;
              const title = pick(alert.title_ar, alert.title_en);
              const href = alertHref(alert);
              const unread = alert.read_at === null;
              return (
                <CardRow
                  key={alert.alert_id}
                  aside={
                    <div className="flex flex-wrap gap-1.5">
                      {unread ? (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={busy === alert.alert_id}
                          onClick={() => void markRead(alert)}
                        >
                          <CheckIcon aria-hidden="true" />
                          {t('alerts.markRead')}
                          <span className="sr-only">: {title}</span>
                        </Button>
                      ) : null}
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy === alert.alert_id}
                        onClick={() => void dismiss(alert)}
                      >
                        <XIcon aria-hidden="true" />
                        {t('alerts.dismiss')}
                        <span className="sr-only">: {title}</span>
                      </Button>
                    </div>
                  }
                >
                  <span className="flex flex-wrap items-center gap-2">
                    <Badge tone={look.tone} icon={look.icon}>
                      {t(`alerts.severity.${alert.severity}`)}
                    </Badge>
                    {unread ? null : <span className="text-xs text-muted-foreground">{t('alerts.readMark')}</span>}
                  </span>
                  <span className={cn('text-sm', unread ? 'font-semibold' : 'text-muted-foreground')}>
                    {href ? (
                      <Link href={href} className={linkClasses}>
                        {title}
                      </Link>
                    ) : (
                      title
                    )}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    <time dateTime={alert.created_at}>{dates.instant(alert.created_at)}</time>
                  </span>
                </CardRow>
              );
            })}
          </ul>
          {d.page.has_more ? (
            <div>
              <Button variant="outline" size="sm" onClick={() => void loadMore()} disabled={loadingMore}>
                {loadingMore ? t('people:common.loadingMore') : t('people:common.loadMore')}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </TodayCard>
  );
}
