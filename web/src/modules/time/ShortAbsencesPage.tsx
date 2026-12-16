import { CalendarClockIcon, PlusIcon, UserRoundXIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CancelDialog } from '@/modules/approvals/RequestDialogs';
import { LoadMore, Notice, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { peopleApi } from '@/modules/people/peopleApi';
import { EmployeePicker } from './EmployeePicker';
import { ShortAbsenceDialog } from './ShortAbsenceDialog';
import { ShortAbsenceStatusBadge, WithdrawShortAbsenceDialog, WithdrawalNote, useMayWithdraw } from './ShortAbsenceParts';
import { TIME_PATHS, readShortAbsencesQuery } from './paths';
import { monthUse } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import { isoWeekday } from './timeModel';
import type { ShortAbsence } from './timeTypes';
import { ClockRange, useDuration, useEmployeeDirectory, useMonthLabel, useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/**
 * `/time/short-absences` — my short absences (T-0207): what is left of the month's limit, "ask", and every
 * request with its state. HR and managers open somebody else's with `?employee=`.
 */
export function ShortAbsencesPage() {
  const { t } = useTimeTranslation();
  const query = readShortAbsencesQuery(useLocationSearch());
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const employeeId = query.employee ?? myId;

  return (
    <>
      <PageHeader title={t('short.title')} subtitle={t('short.subtitle')} />
      <EmployeePicker
        value={query.employee ?? ''}
        myId={myId}
        myself={t('short.myself')}
        onChange={(id) => navigate(TIME_PATHS.shortAbsences({ employee: id || undefined }), { replace: true })}
      />
      {/* Whose page it is decides what may be done: never shown before that is known. */}
      {me.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : me.state.status === 'failed' && !query.employee ? (
        <ApiFailureState failure={me.state.failure} onRetry={me.reload} />
      ) : employeeId ? (
        <Absences key={employeeId} employeeId={employeeId} isMe={employeeId === myId} date={query.date} ask={query.ask} />
      ) : (
        <EmptyState icon={UserRoundXIcon} title={t('calendar.notLinkedTitle')} description={t('short.notLinked')} />
      )}
    </>
  );
}

const NOBODY: ClientResult<null> = { data: null, response: new Response() };

/** The name of somebody else, from the list the pickers use or his own record; '' until it is known. */
function usePersonName(id: string, isMe: boolean): { name: string; failed: boolean } {
  const client = useApiClient();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const known = directory.name(id);
  const ask = !isMe && !known && directory.people.state.status !== 'loading';
  const person = useApiLoad(() => (ask ? peopleApi.getEmployee(client, id) : Promise.resolve(NOBODY)), [client, id, ask]);
  const read = person.state.status === 'ready' && person.state.data ? pick(person.state.data.full_name_ar, person.state.data.full_name_en) : '';
  return { name: known || read, failed: ask && person.state.status === 'failed' };
}

function Absences({ employeeId, isMe, date, ask }: { employeeId: string; isMe: boolean; date: string | null; ask: boolean }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const today = useTodayCivilDate();
  const person = usePersonName(employeeId, isMe);
  const maySubmit = can(isMe ? PERMISSION.timeCorrectionSubmit : PERMISSION.timeCorrectionSubmitOnBehalf);
  const list = usePaged((cursor) => timeApi.listShortAbsences(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [notice, setNotice] = useState<string | null>(null);
  const [withdrawing, setWithdrawing] = useState<ShortAbsence | null>(null);
  const [cancelling, setCancelling] = useState<ShortAbsence | null>(null);
  /** The month's use is read again after every change. */
  const [changes, setChanges] = useState(0);

  const replace = (row: ShortAbsence) => list.update((items) => items.map((item) => (item.id === row.id ? row : item)));
  const employee = isMe ? undefined : employeeId;
  const open = (asking: boolean) => navigate(TIME_PATHS.shortAbsences({ employee, ask: asking }), { replace: true });
  function done(text: string) {
    setNotice(t(text));
    setChanges((n) => n + 1);
  }

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-semibold">{isMe ? t('short.mine') : person.name ? t('short.of', { name: person.name }) : t('short.requests')}</h2>
        {maySubmit && (isMe || person.name) ? (
          <Button type="button" className="max-sm:w-full" onClick={() => open(true)}>
            <PlusIcon aria-hidden="true" />
            {t('short.ask')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {ask && !maySubmit ? (
        <InlineMessage tone="warning" role="alert" className="mb-4">
          {t(isMe ? 'short.notAllowed' : 'short.notAllowedFor')}
        </InlineMessage>
      ) : null}
      {person.failed ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('short.noName')}
        </InlineMessage>
      ) : null}
      {maySubmit ? <MonthCard key={changes} employeeId={employee} today={today} /> : null}
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={CalendarClockIcon} title={t('short.emptyTitle')} description={t(maySubmit ? 'short.empty' : 'short.emptyRead')} />
      ) : (
        <>
          <AbsenceList items={list.items} label={t('short.requests')} onWithdraw={setWithdrawing} onCancel={setCancelling} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {ask && maySubmit && (isMe || person.name) ? (
        <ShortAbsenceDialog
          date={date}
          employeeId={employee}
          employeeName={isMe ? undefined : person.name}
          onClose={() => open(false)}
          onSubmitted={(absence) => {
            open(false);
            list.update((items) => [absence, ...items]);
            done('short.sent');
          }}
        />
      ) : null}
      {withdrawing ? (
        <WithdrawShortAbsenceDialog
          absence={withdrawing}
          own={isMe}
          onClose={(stale) => {
            setWithdrawing(null);
            if (stale) list.reload();
          }}
          onWithdrawn={(absence) => {
            setWithdrawing(null);
            replace(absence);
            done('short.withdraw.done');
          }}
        />
      ) : null}
      {cancelling?.approval_request_id ? (
        <CancelDialog
          request={{ id: cancelling.approval_request_id }}
          onClose={() => setCancelling(null)}
          onCancelled={() => {
            // The record follows its request a moment later (worker), so the row is changed here.
            replace({ ...cancelling, status: 'CANCELLED' });
            setCancelling(null);
            done('short.cancelled');
          }}
        />
      ) : null}
    </>
  );
}

/** What is left of this month's limit, before any form is opened. A failure leaves the page as it is. */
function MonthCard({ employeeId, today }: { employeeId?: string; today: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const duration = useDuration();
  const monthLabel = useMonthLabel();
  const { state } = useApiLoad(() => timeApi.previewShortAbsence(client, { work_date: today, employee_id: employeeId }), [client, today, employeeId]);
  if (state.status !== 'ready') return null;
  const use = monthUse({ ...state.data, minutes: null });
  const cells: Array<[string, string]> = [
    [t('short.limit.used', { month: monthLabel(today.slice(0, 7)) }), duration(use.used)],
    ...(use.limit === null
      ? []
      : ([
          [t('short.limit.limit'), duration(use.limit)],
          [t('short.limit.left'), duration(use.left)],
        ] as Array<[string, string]>)),
  ];
  return (
    <section aria-label={t('short.limit.title')} className="mb-6 rounded-card border border-border bg-card p-4">
      <dl className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        {cells.map(([label, value]) => (
          <div key={label}>
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-base font-semibold">{value}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-3 text-xs text-muted-foreground">{t(use.limit === null ? 'short.limit.none' : 'short.limit.counts')}</p>
    </section>
  );
}

/** A list, not a table: it reads the same on a phone and on a wide screen. */
function AbsenceList({
  items,
  label,
  onWithdraw,
  onCancel,
}: {
  items: readonly ShortAbsence[];
  label: string;
  onWithdraw: (absence: ShortAbsence) => void;
  onCancel: (absence: ShortAbsence) => void;
}) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const duration = useDuration();
  const mayWithdraw = useMayWithdraw();
  const membership = useMyMembershipId();
  return (
    <ul aria-label={label} className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
      {items.map((absence) => {
        const date = `${t(`weekday.${isoWeekday(absence.work_date)}`)} ${dates.civil(absence.work_date)}`;
        const request = absence.approval_request_id;
        return (
          <li key={absence.id} className="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 flex-col gap-1 text-sm">
              <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className="font-semibold">{date}</span>
                <ShortAbsenceStatusBadge status={absence.status} />
              </p>
              <p>
                <ClockRange from={absence.starts_at} to={absence.ends_at} /> · {duration(absence.minutes)}
              </p>
              <p className="break-words text-muted-foreground">{absence.reason}</p>
              {absence.over_limit && absence.limit_minutes !== null ? (
                <p className="text-xs font-medium text-warning-fg">
                  {t('short.limit.wasOver', { total: duration(absence.month_minutes), limit: duration(absence.limit_minutes) })}
                </p>
              ) : null}
              {absence.withdrawal ? (
                <div className="text-xs text-muted-foreground">
                  <WithdrawalNote absence={absence} />
                </div>
              ) : null}
            </div>
            <div className="flex shrink-0 flex-wrap items-center gap-2">
              {request ? (
                <Link
                  href={APPROVALS_PATHS.request(request)}
                  className="inline-flex min-h-11 items-center text-sm text-primary underline-offset-4 hover:underline sm:min-h-0"
                  aria-label={t('short.followOf', { date })}
                >
                  {t('short.follow')}
                </Link>
              ) : null}
              {absence.status === 'PENDING' && request && membership !== null && absence.requested_by_membership_id === membership ? (
                <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={t('short.cancelOf', { date })} onClick={() => onCancel(absence)}>
                  {t('short.cancel')}
                </Button>
              ) : null}
              {mayWithdraw(absence) ? (
                <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-label={t('short.withdraw.actionOf', { date })} onClick={() => onWithdraw(absence)}>
                  {t('short.withdraw.action')}
                </Button>
              ) : null}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
