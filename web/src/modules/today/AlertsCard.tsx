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
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { type TodayAlert, type TodayAlertPage, todayApi } from './todayApi';
import { CardRow, CountChip, DaysLeft, TodayCard, linkClasses } from './todayUi';
import { useTodayTranslation } from './useTodayTranslation';

type Urgency = 'INFO' | 'WARNING' | 'CRITICAL';

/** The API has no severity: passed or within 7 days is urgent, within 30 a warning, the rest info. */
export function alertUrgency(alert: Pick<TodayAlert, 'days_left'>): Urgency {
  if (alert.days_left <= 7) return 'CRITICAL';
  if (alert.days_left <= 30) return 'WARNING';
  return 'INFO';
}

const URGENCY_LOOK: Record<Urgency, { tone: 'info' | 'warning' | 'danger'; icon: LucideIcon }> = {
  INFO: { tone: 'info', icon: InfoIcon },
  WARNING: { tone: 'warning', icon: TriangleAlertIcon },
  CRITICAL: { tone: 'danger', icon: CircleAlertIcon },
};

function alertHref(alert: TodayAlert): string | null {
  if (alert.kind === 'APPROVAL_OVERDUE') return APPROVALS_PATHS.request(alert.subject_id);
  return alert.employee ? PEOPLE_PATHS.employee(alert.employee.id) : null;
}

/** The alert's sentence, from its kind (the API sends codes, the UI owns the words). */
function useAlertTitle() {
  const { t } = useTodayTranslation();
  const { t: tp } = usePeopleTranslation();
  const { pick } = useBilingual();
  return (alert: TodayAlert): string => {
    const name = alert.employee ? pick(alert.employee.full_name_ar, alert.employee.full_name_en) : '';
    if (alert.kind === 'DOCUMENT_EXPIRING') {
      const doc = alert.detail_code ? tp(`docType.${alert.detail_code}`) : t('alerts.document');
      return alert.days_left < 0 ? t('alerts.kind.DOCUMENT_EXPIRED', { doc, name }) : t('alerts.kind.DOCUMENT_EXPIRING', { doc, name });
    }
    if (alert.kind === 'APPROVAL_OVERDUE') {
      return name ? t('alerts.kind.APPROVAL_OVERDUE_FOR', { name }) : t('alerts.kind.APPROVAL_OVERDUE');
    }
    return t(`alerts.kind.${alert.kind}`, { name });
  };
}

/**
 * Alerts in the user's scope, soonest due date first: mark read, dismiss (for this user only), open
 * the record. Each action is one call; the list updates on success. The unread count is of the loaded
 * pages (the API has no total).
 */
export function AlertsCard({ refreshKey, className }: { refreshKey: number; className?: string }) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const title = useAlertTitle();
  const { state, reload, setData } = useApiLoad(() => todayApi.alerts(client), [client, refreshKey]);
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const [loadingMore, setLoadingMore] = useState(false);
  const listRef = useRef<HTMLUListElement>(null);

  async function act(alert: TodayAlert, call: () => ReturnType<typeof todayApi.markAlertRead>, next: (d: TodayAlertPage) => TodayAlertPage) {
    if (state.status !== 'ready') return false;
    setBusy(alert.id);
    setFailure(null);
    const outcome = await callApi(call);
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    setData(next(state.data));
    return true;
  }

  async function markRead(alert: TodayAlert) {
    await act(
      alert,
      () => todayApi.markAlertRead(client, alert.id),
      (d) => ({ ...d, items: d.items.map((item) => (item.id === alert.id ? { ...item, read: true } : item)) }),
    );
  }

  async function dismiss(alert: TodayAlert) {
    const done = await act(
      alert,
      () => todayApi.dismissAlert(client, alert.id),
      (d) => ({ ...d, items: d.items.filter((item) => item.id !== alert.id) }),
    );
    if (!done) return;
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
    setData({ items: appendUnique(state.data.items, outcome.data.items), page: outcome.data.page });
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
        const unread = d.items.filter((item) => !item.read).length;
        return <CountChip tone={unread ? 'warning' : 'muted'}>{t('alerts.unread', { n: unread })}</CountChip>;
      }}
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
              const urgency = alertUrgency(alert);
              const look = URGENCY_LOOK[urgency];
              const text = title(alert);
              const href = alertHref(alert);
              const unread = !alert.read;
              return (
                <CardRow
                  key={alert.id}
                  aside={
                    <div className="flex flex-wrap gap-1.5">
                      {unread ? (
                        <Button size="sm" variant="outline" disabled={busy === alert.id} onClick={() => void markRead(alert)}>
                          <CheckIcon aria-hidden="true" />
                          {t('alerts.markRead')}
                          <span className="sr-only">: {text}</span>
                        </Button>
                      ) : null}
                      <Button size="sm" variant="ghost" disabled={busy === alert.id} onClick={() => void dismiss(alert)}>
                        <XIcon aria-hidden="true" />
                        {t('alerts.dismiss')}
                        <span className="sr-only">: {text}</span>
                      </Button>
                    </div>
                  }
                >
                  <span className="flex flex-wrap items-center gap-2">
                    <Badge tone={look.tone} icon={look.icon}>
                      {t(`alerts.severity.${urgency}`)}
                    </Badge>
                    {alert.kind === 'APPROVAL_OVERDUE' ? null : <DaysLeft days={alert.days_left} />}
                    {unread ? null : <span className="text-xs text-muted-foreground">{t('alerts.readMark')}</span>}
                  </span>
                  <span className={cn('text-sm', unread ? 'font-semibold' : 'text-muted-foreground')}>
                    {href ? (
                      <Link href={href} className={linkClasses}>
                        {text}
                      </Link>
                    ) : (
                      text
                    )}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {t('alerts.due', { date: dates.civil(alert.due_date) })}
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
