import type { Schemas } from '@datropix/api-client';
import { PencilLineIcon, UserRoundXIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, NotSet, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { monthDays, monthOf, monthRange } from '@/modules/leave/leaveModel';
import { useLeaveTypes } from '@/modules/leave/leaveUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { CorrectionDialog } from './CorrectionDialog';
import { EmployeePicker } from './EmployeePicker';
import { MyMonthSheet, useLateCorrectionNote } from './sheet/MyMonthSheet';
import { sheetApi } from './sheet/sheetApi';
import { waitingByDay } from './outsidePunchesModel';
import { TIME_PATHS, readAttendanceQuery } from './paths';
import { ISO_WEEK_ORDER, formatDuration, isCorrectable, monthWeeks } from './timeModel';
import { timeApi } from './timeApi';
import type { AttendanceCorrection, AttendanceDay, AttendanceTotals } from './timeTypes';
import {
  Clock,
  CorrectionStatusBadge,
  DayStatusBadge,
  NoDeductionNote,
  MonthNav,
  timeTdClasses,
  timeThClasses,
  useMonthLabel,
  useMyEmployee,
  useShifts,
} from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

const NONE_OUTSIDE: ClientResult<Schemas['OutsidePunchPage']> = { data: { items: [], page: { has_more: false, next_cursor: null } }, response: new Response() };

/**
 * `/time/attendance` — one employee's month as a calendar (status, in / out, late minutes), the
 * month's totals, "Request correction" on a day, and the employee's corrections. Without
 * `?employee=` it is my own month; HR / managers pick someone (`?employee=<id>&month=YYYY-MM`).
 */
export function AttendanceCalendarPage() {
  const { t } = useTimeTranslation();
  const query = readAttendanceQuery(useLocationSearch());
  const me = useMyEmployee();
  const today = useTodayCivilDate();
  const month = query.month && query.month <= monthOf(today) ? query.month : monthOf(today);
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const employeeId = query.employee ?? myId;

  const go = (next: { employee?: string | null; month?: string }) => {
    const employee = next.employee === undefined ? query.employee : next.employee;
    const target = next.month ?? month;
    navigate(employee ? TIME_PATHS.employeeMonth(employee, target) : `${TIME_PATHS.attendance}?month=${target}`, { replace: true });
  };

  return (
    <>
      <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />
      <EmployeePicker value={query.employee ?? ''} myId={myId} myself={t('calendar.myself')} onChange={(id) => go({ employee: id || null })} />
      {!query.employee && me.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : !query.employee && me.state.status === 'failed' ? (
        <ApiFailureState failure={me.state.failure} onRetry={me.reload} />
      ) : employeeId ? (
        <EmployeeMonth
          key={`${employeeId}|${month}`}
          employeeId={employeeId}
          isMe={employeeId === myId}
          month={month}
          today={today}
          onMonth={(next) => go({ month: next })}
        />
      ) : (
        <EmptyState icon={UserRoundXIcon} title={t('calendar.notLinkedTitle')} description={t('calendar.notLinked')} />
      )}
    </>
  );
}

function EmployeeName({ id }: { id: string }) {
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  return state.status === 'ready' ? <>{pick(state.data.full_name_ar, state.data.full_name_en)}</> : null;
}

function EmployeeMonth({
  employeeId,
  isMe,
  month,
  today,
  onMonth,
}: {
  employeeId: string;
  isMe: boolean;
  month: string;
  today: string;
  onMonth: (month: string) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const { from, to: monthEnd } = monthRange(month);
  const to = monthEnd > today ? today : monthEnd;
  const attendance = useApiLoad(() => timeApi.employeeAttendance(client, employeeId, from, to), [client, employeeId, from, to]);
  const corrections = useApiLoad(() => timeApi.listCorrections(client, { employee_id: employeeId }), [client, employeeId]);
  const person = useApiLoad(() => peopleApi.getEmployee(client, employeeId), [client, employeeId]);
  const [correcting, setCorrecting] = useState<{ date: string; day: AttendanceDay | null } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const lateNote = useLateCorrectionNote();
  const name = person.state.status === 'ready' ? pick(person.state.data.full_name_ar, person.state.data.full_name_en) : undefined;
  const canCorrect = isMe ? permissions.can(PERMISSION.timeCorrectionSubmit) : permissions.can(PERMISSION.timeCorrectionSubmitOnBehalf);

  // HR sees on the day why a punch is missing: one waits outside the windows (T-0255). The page that accepts it needs both rights.
  const mayAccept = permissions.can(PERMISSION.timeAttendanceRead) && permissions.can(PERMISSION.timePunchManage);
  const outside = useApiLoad(
    () => (mayAccept ? timeApi.listOutsidePunches(client, { employee_id: employeeId, from, to, state: 'OPEN', limit: 200 }) : Promise.resolve(NONE_OUTSIDE)),
    [client, employeeId, from, to, mayAccept],
  );

  const byDate = (date: string) =>
    attendance.state.status === 'ready' ? (attendance.state.data.days.find((day) => day.date === date) ?? null) : null;

  return (
    <>
      {!isMe ? (
        <p className="mb-2 text-sm font-medium">
          <EmployeeName id={employeeId} />
        </p>
      ) : null}
      <div className="flex flex-wrap items-start justify-between gap-x-4">
        <MonthNav month={month} today={today} onChange={onMonth} />
        <Link
          href={TIME_PATHS.shortAbsences({ employee: isMe ? undefined : employeeId })}
          className="mb-4 inline-flex min-h-11 items-center text-sm text-primary underline-offset-4 hover:underline"
        >
          {t(isMe ? 'short.openMine' : 'short.openOf')}
        </Link>
      </div>
      <Notice text={notice} />
      {isMe ? <MyMonth month={month} canCorrect={canCorrect} onCorrect={(date) => setCorrecting({ date, day: byDate(date) })} onConfirmed={setConfirmed} /> : null}
      {attendance.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : attendance.state.status === 'failed' ? (
        <ApiFailureState failure={attendance.state.failure} onRetry={attendance.reload} />
      ) : (
        <>
          {attendance.state.data.computed_to === null || attendance.state.data.computed_to < to ? (
            <InlineMessage tone="info" className="mb-4">
              {attendance.state.data.computed_to
                ? t('calendar.computedTo', { date: dates.civil(attendance.state.data.computed_to) })
                : t('calendar.nothingComputed')}
            </InlineMessage>
          ) : null}
          {outside.state.status === 'failed' && outside.state.failure.kind !== 'denied' ? (
            <InlineMessage tone="warning" className="mb-4">{t('outsideWindow.unread')}</InlineMessage>
          ) : null}
          <MonthGrid
            month={month}
            waiting={outside.state.status === 'ready' ? waitingByDay(outside.state.data.items) : undefined}
            waitingPath={(date) => TIME_PATHS.outsidePunches({ employee: employeeId, from: date, to: date })}
            label={monthLabel(month)}
            days={attendance.state.data.days}
            canCorrect={canCorrect}
            onCorrect={(date, day) => setCorrecting({ date, day })}
            askPath={(date) => TIME_PATHS.shortAbsences({ employee: isMe ? undefined : employeeId, date, ask: true })}
          />
          <TotalsList totals={attendance.state.data.totals} />
        </>
      )}
      <h2 className="mb-3 mt-8 text-base font-semibold">{t('corrections.title')}</h2>
      {corrections.state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : corrections.state.status === 'failed' ? (
        <ApiFailureState failure={corrections.state.failure} onRetry={corrections.reload} />
      ) : corrections.state.data.items.length === 0 ? (
        <EmptyState icon={PencilLineIcon} title={t('corrections.emptyTitle')} description={t('corrections.empty')} />
      ) : (
        <CorrectionTable items={corrections.state.data.items} />
      )}
      {correcting ? (
        <CorrectionDialog
          workDate={correcting.date}
          day={correcting.day}
          employeeId={isMe ? undefined : employeeId}
          employeeName={isMe ? undefined : name}
          note={confirmed ? lateNote : undefined}
          onClose={() => setCorrecting(null)}
          onSubmitted={() => {
            setCorrecting(null);
            setNotice(t('correction.submitted'));
            corrections.reload();
          }}
        />
      ) : null}
    </>
  );
}

/** The state of the employee's own sheet, above his calendar; a failure here leaves the rest of the page as it is. */
function MyMonth({
  month,
  canCorrect,
  onCorrect,
  onConfirmed,
}: {
  month: string;
  canCorrect: boolean;
  onCorrect: (date: string) => void;
  onConfirmed: (confirmed: boolean) => void;
}) {
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => sheetApi.myMonth(client, month), [client, month]);
  const isConfirmed = state.status === 'ready' && state.data.status === 'CONFIRMED';
  useEffect(() => onConfirmed(isConfirmed), [isConfirmed, onConfirmed]);
  return <MyMonthSheet state={state} onRetry={reload} onCorrect={canCorrect ? onCorrect : undefined} />;
}

/** The month as a Sunday-first calendar table; each day cell = status + times + late minutes. */
function MonthGrid({
  month,
  waiting,
  waitingPath,
  label,
  days,
  canCorrect,
  onCorrect,
  askPath,
}: {
  month: string;
  /** Punches that wait outside the windows, by day. */
  waiting?: ReadonlyMap<string, number>;
  waitingPath: (date: string) => string;
  label: string;
  days: readonly AttendanceDay[];
  canCorrect: boolean;
  onCorrect: (date: string, day: AttendanceDay | null) => void;
  /** The short absence form of a day (the same right as a correction). */
  askPath: (date: string) => string;
}) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const leaveTypes = useLeaveTypes();
  const shifts = useShifts();
  const byDate = new Map(days.map((day) => [day.date, day]));
  const weeks = monthWeeks(monthDays(month));
  return (
    // On a phone the days stand under each other, with their weekday: seven columns do not fit (T-0230).
    <TableRegion label={t('calendar.caption', { month: label })}>
      <table className="stack-table w-full table-fixed border-collapse text-xs max-sm:text-sm sm:min-w-3xl">
        <caption className="sr-only">{t('calendar.caption', { month: label })}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {ISO_WEEK_ORDER.map((day) => (
              <th key={day} scope="col" className="px-2 py-2 text-start font-medium">
                {t(`weekday.${day}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weeks.map((week, index) => (
            <tr key={index} className="border-t border-border align-top">
              {week.map((date, cell) => {
                if (!date) return <td key={cell} className="bg-muted p-2" />;
                const day = byDate.get(date) ?? null;
                return (
                  <td key={date} className="border-border p-2 max-sm:not-last:border-b sm:h-28 sm:border-s">
                    <div className="flex items-start justify-between gap-1">
                      <span className="font-semibold tabular-nums max-sm:hidden" aria-label={dates.civil(date)}>
                        {Number(date.slice(8))}
                      </span>
                      <span className="font-semibold tabular-nums sm:hidden">
                        {t(`weekday.${ISO_WEEK_ORDER[cell]!}`)} {Number(date.slice(8))}
                      </span>
                      {day?.corrected ? <span className="text-muted-foreground">{t('day.corrected')}</span> : null}
                    </div>
                    {day ? (
                      <div className="mt-1 flex flex-col items-start gap-1">
                        <DayStatusBadge day={day} />
                        {day.status === 'ON_LEAVE' && day.leave_type_code ? (
                          <span className="text-muted-foreground">{leaveTypes.name(day.leave_type_code)}</span>
                        ) : null}
                        {day.check_in || day.check_out ? (
                          <span>
                            <Clock instant={day.check_in} /> – <Clock instant={day.check_out} />
                          </span>
                        ) : null}
                        {day.late_minutes > 0 ? (
                          <span className="font-medium text-warning-fg">{t('calendar.lateBy', { n: day.late_minutes })}</span>
                        ) : null}
                        {day.early_leave_minutes > 0 ? (
                          <span className="text-muted-foreground">{t('calendar.earlyBy', { n: day.early_leave_minutes })}</span>
                        ) : null}
                        {day.excused_minutes ? <span className="text-success-fg">{t('short.coveredDay', { n: day.excused_minutes })}</span> : null}
                        {day.missing_punch ? <span className="text-muted-foreground">{t('day.missingPunch')}</span> : null}
                        <NoDeductionNote day={day} />
                        {waiting?.get(date) ? (
                          <Link
                            href={waitingPath(date)}
                            className="inline-flex items-center self-start text-xs font-medium text-warning-fg underline underline-offset-4 max-sm:min-h-11 max-sm:text-sm"
                            aria-label={t('outsideWindow.onDayLink', { date: dates.civil(date), n: waiting.get(date) })}
                          >
                            {t('outsideWindow.onDay', { n: waiting.get(date) })}
                          </Link>
                        ) : null}
                        {day.shift_id && day.status === 'PRESENT' ? (
                          <span className="sr-only">{t('calendar.shift', { name: shifts.name(day.shift_id) })}</span>
                        ) : null}
                        {canCorrect && isCorrectable(day.status) ? (
                          <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            className="h-auto self-start px-1 py-0.5 text-xs max-sm:min-h-11 max-sm:text-sm"
                            onClick={() => onCorrect(date, day)}
                            aria-label={t('calendar.correctDay', { date: dates.civil(date) })}
                          >
                            {t('calendar.correct')}
                          </Button>
                        ) : null}
                        {canCorrect && day.late_minutes + day.early_leave_minutes > (day.excused_minutes ?? 0) ? (
                          <Link
                            href={askPath(date)}
                            className="inline-flex items-center self-start px-1 py-0.5 text-xs font-medium text-primary underline-offset-4 hover:underline max-sm:min-h-11 max-sm:text-sm"
                            aria-label={t('short.askDay', { date: dates.civil(date) })}
                          >
                            {t('short.ask')}
                          </Link>
                        ) : null}
                      </div>
                    ) : (
                      <span className="mt-1 block text-muted-foreground">{t('calendar.notComputed')}</span>
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

function TotalsList({ totals }: { totals: AttendanceTotals }) {
  const { t } = useTimeTranslation();
  const items: Array<[string, string | number]> = [
    [t('totals.present_days'), totals.present_days],
    [t('totals.absent_days'), totals.absent_days],
    [t('totals.leave_days'), totals.leave_days],
    [t('totals.late_days'), totals.late_days],
    [t('totals.late_minutes'), totals.late_minutes],
    [t('totals.early_leave_minutes'), totals.early_leave_minutes],
    [t('totals.missing_punch_days'), totals.missing_punch_days],
    [t('totals.worked_hours'), formatDuration(totals.worked_minutes)],
  ];
  return (
    <section aria-labelledby="month-totals" className="mt-6">
      <h2 id="month-totals" className="mb-3 text-base font-semibold">
        {t('totals.title')}
      </h2>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        {items.map(([label, value]) => (
          <div key={label} className="rounded-card border border-border bg-card p-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-xl font-semibold tabular-nums">
              <bdi dir="ltr">{value}</bdi>
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

export function CorrectionTable({ items }: { items: readonly AttendanceCorrection[] }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  return (
    <TableRegion label={t('corrections.title')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('corrections.title')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={timeThClasses}>{t('corrections.col.date')}</th>
            <th scope="col" className={timeThClasses}>{t('col.in')}</th>
            <th scope="col" className={timeThClasses}>{t('col.out')}</th>
            <th scope="col" className={timeThClasses}>{t('corrections.col.reason')}</th>
            <th scope="col" className={timeThClasses}>{t('col.status')}</th>
            <th scope="col" className={timeThClasses}>{t('corrections.col.approval')}</th>
          </tr>
        </thead>
        <tbody>
          {items.map((correction) => (
            <tr key={correction.id} className="border-t border-border">
              <th scope="row" className={timeThClasses}>
                {dates.civil(correction.work_date)}
              </th>
              <td className={timeTdClasses}>
                <Clock instant={correction.check_in_at} />
              </td>
              <td className={timeTdClasses}>
                <Clock instant={correction.check_out_at} />
              </td>
              <td className={timeTdClasses}>{correction.reason}</td>
              <td className={timeTdClasses}>
                <CorrectionStatusBadge status={correction.status} />
              </td>
              <td className={timeTdClasses}>
                {correction.approval_request_id ? (
                  <Link
                    href={APPROVALS_PATHS.request(correction.approval_request_id)}
                    className="text-primary underline-offset-4 hover:underline"
                    aria-label={t('corrections.approvalLink', { date: dates.civil(correction.work_date) })}
                  >
                    {t('corrections.approvalView')}
                  </Link>
                ) : (
                  <NotSet />
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}
