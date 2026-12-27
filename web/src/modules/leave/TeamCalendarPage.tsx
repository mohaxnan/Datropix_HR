import { ChevronLeftIcon, ChevronRightIcon, TreePalmIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { HalfDayLine, useHalfDayText } from './HalfDayUi';
import { requestX100 } from './halfDayModel';
import { DEFAULT_WEEKEND, formatDaysX100, monthDays, monthOf, monthRange, overlaps, shiftMonth, weekday } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { Holiday, LeaveRequest } from './leaveTypes';
import { useEmployeeNames } from './LeaveBalancesPage';
import { LeaveStatusBadge, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { holidayScope, holidayStatus, holidaysByDay, touches } from './holidaysModel';
import { useHolidayDates } from './useHolidayDates';
import { useLeaveTranslation } from './useLeaveTranslation';

/** The mark of a half-day leave in a day cell (T-0253); its border still says approved or pending, its words the half. */
const HALF_MARK = '◐';

/** The calendar reads the newest leave requests (by start date) of each status, one page each. */
export const CALENDAR_PAGE = 200;

/** Requests that touch the month, one row per employee (sorted by name). */
export function calendarRows(
  requests: readonly LeaveRequest[],
  month: string,
  nameOf: (employeeId: string) => string,
): Array<{ employeeId: string; name: string; requests: LeaveRequest[] }> {
  const { from, to } = monthRange(month);
  const byEmployee = new Map<string, LeaveRequest[]>();
  for (const request of requests) {
    if (!overlaps(request, from, to)) continue;
    const list = byEmployee.get(request.employee_id) ?? [];
    list.push(request);
    byEmployee.set(request.employee_id, list);
  }
  return [...byEmployee.entries()]
    .map(([employeeId, list]) => ({ employeeId, name: nameOf(employeeId), requests: list }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** `/leave/calendar` — who is off this month (approved, and pending shown apart), public holidays, weekends. */
export function TeamCalendarPage() {
  const { t } = useLeaveTranslation();
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const holidayDates = useHolidayDates();
  const today = useTodayCivilDate();
  const leaveTypes = useLeaveTypes();
  const names = useEmployeeNames();
  const halfText = useHalfDayText();
  const [month, setMonth] = useState(() => monthOf(today));
  const year = Number(month.slice(0, 4));
  const approved = useApiLoad(() => leaveApi.listRequests(client, { status: 'APPROVED', limit: CALENDAR_PAGE }), [client]);
  const pending = useApiLoad(() => leaveApi.listRequests(client, { status: 'PENDING', limit: CALENDAR_PAGE }), [client]);
  const holidays = useApiLoad(() => leaveApi.listHolidays(client, year), [client, year]);

  const monthLabel = new Intl.DateTimeFormat(locale === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', {
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(new Date(`${month}-01T00:00:00Z`));

  const header = (
    <div className="mb-4 flex flex-wrap items-center gap-2">
      <Button type="button" variant="outline" size="sm" onClick={() => setMonth((m) => shiftMonth(m, -1))}>
        <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
        {t('calendar.prev')}
      </Button>
      <h2 className="min-w-40 text-center text-base font-semibold" aria-live="polite">
        {monthLabel}
      </h2>
      <Button type="button" variant="outline" size="sm" onClick={() => setMonth((m) => shiftMonth(m, 1))}>
        {t('calendar.next')}
        <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
      {month !== monthOf(today) ? (
        <Button type="button" variant="ghost" size="sm" onClick={() => setMonth(monthOf(today))}>
          {t('calendar.thisMonth')}
        </Button>
      ) : null}
    </div>
  );

  if (approved.state.status === 'loading' || pending.state.status === 'loading') {
    return (
      <>
        <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />
        {header}
        <LoadingState lines={8} />
      </>
    );
  }
  if (approved.state.status === 'failed') {
    return (
      <>
        <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />
        <ApiFailureState failure={approved.state.failure} onRetry={approved.reload} />
      </>
    );
  }

  const pendingItems = pending.state.status === 'ready' ? pending.state.data.items : [];
  const all = [...approved.state.data.items, ...pendingItems];
  const truncated =
    approved.state.data.page.has_more || (pending.state.status === 'ready' && pending.state.data.page.has_more);
  const nameOf = (id: string) => {
    const employee = names.get(id);
    return employee ? pick(employee.full_name_ar, employee.full_name_en) : t('hr.unknownEmployee');
  };
  const rows = calendarRows(all, month, nameOf);
  const days = monthDays(month);
  const holidayList: Holiday[] = holidays.state.status === 'ready' ? holidays.state.data.items : [];
  // T-0254 S4: ranges; only CONFIRMED ones apply, and only a whole-company one greys a day for everybody.
  const monthSpan = monthRange(month);
  const holidayOn = holidaysByDay(holidayList, monthSpan.from, monthSpan.to).everyone;
  const monthHolidays = holidayList.filter((holiday) => holidayStatus(holiday) === 'CONFIRMED' && touches(holiday, monthSpan.from, monthSpan.to));

  return (
    <>
      <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />
      {header}
      {truncated ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('calendar.truncated')}
        </InlineMessage>
      ) : null}
      {pending.state.status === 'failed' ? <p className="mb-2 text-sm text-muted-foreground">{t('calendar.pendingFailed')}</p> : null}
      <Legend />
      {rows.length === 0 ? (
        <EmptyState icon={TreePalmIcon} title={t('calendar.emptyTitle')} description={t('calendar.empty')} />
      ) : (
        <TableRegion label={t('calendar.caption', { month: monthLabel })}>
          <table className="w-full border-collapse text-xs">
            <caption className="sr-only">{t('calendar.caption', { month: monthLabel })}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className="sticky start-0 z-10 bg-muted px-3 py-2 text-start font-medium">
                  {t('col.employee')}
                </th>
                {days.map((day) => {
                  const off = DEFAULT_WEEKEND.includes(weekday(day)) || holidayOn.has(day);
                  return (
                    <th
                      key={day}
                      scope="col"
                      className={cn('min-w-7 px-0.5 py-2 text-center font-medium tabular-nums', off && 'text-muted-foreground/70', day === today && 'text-primary')}
                    >
                      <abbr title={dates.civil(day)} className="no-underline">
                        {Number(day.slice(8))}
                      </abbr>
                    </th>
                  );
                })}
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.employeeId} className="border-t border-border">
                  <th scope="row" className="sticky start-0 z-10 whitespace-nowrap bg-card px-3 py-2 text-start font-medium">
                    {row.name}
                  </th>
                  {days.map((day) => {
                    // The two halves of one day are two requests (T-0253): the cell then reads as a whole day.
                    const onDay = row.requests.filter((r) => r.start_date <= day && r.end_date >= day);
                    const request = onDay[0];
                    const half = onDay.length === 1 ? (request?.half_day ?? null) : null;
                    const cellWords = (r: LeaveRequest) => {
                      const said = { day: dates.civil(day), type: leaveTypes.name(r.leave_type_code), status: t(`status.${r.status}`) };
                      return r.half_day ? t('calendar.cellHalf', { ...said, part: halfText(r.half_day) }) : t('calendar.cell', said);
                    };
                    const tip = (r: LeaveRequest) =>
                      [leaveTypes.name(r.leave_type_code), r.half_day ? halfText(r.half_day) : null, t(`status.${r.status}`)].filter(Boolean).join(' · ');
                    const off = DEFAULT_WEEKEND.includes(weekday(day)) || holidayOn.has(day);
                    return (
                      <td key={day} className={cn('h-8 p-0.5 text-center', off && 'bg-muted')}>
                        {request ? (
                          <span
                            className={cn(
                              'flex h-full w-full items-center justify-center rounded-badge border',
                              request.status === 'APPROVED'
                                ? 'border-success-border bg-success-bg text-success-fg'
                                : 'border-dashed border-info-border bg-info-bg text-info-fg',
                            )}
                            title={onDay.map(tip).join(' / ')}
                          >
                            <span aria-hidden="true">{half ? HALF_MARK : request.status === 'APPROVED' ? '●' : '○'}</span>
                            <span className="sr-only">{onDay.map(cellWords).join(' / ')}</span>
                          </span>
                        ) : null}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}

      {rows.length > 0 ? (
        <section aria-labelledby="leave-month-list" className="mt-6">
          <h2 id="leave-month-list" className="mb-3 text-base font-semibold">
            {t('calendar.listTitle')}
          </h2>
          <TableRegion label={t('calendar.listTitle')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('calendar.listTitle')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={leaveThClasses}>{t('col.employee')}</th>
                  <th scope="col" className={leaveThClasses}>{t('col.type')}</th>
                  <th scope="col" className={leaveThClasses}>{t('col.from')}</th>
                  <th scope="col" className={leaveThClasses}>{t('col.to')}</th>
                  <th scope="col" className={leaveThClasses}>{t('col.days')}</th>
                  <th scope="col" className={leaveThClasses}>{t('col.status')}</th>
                </tr>
              </thead>
              <tbody>
                {rows.flatMap((row) =>
                  row.requests.map((request) => (
                    <tr key={request.id} className="border-t border-border">
                      <th scope="row" className={leaveThClasses}>{row.name}</th>
                      <td className={leaveTdClasses}>
                        {leaveTypes.name(request.leave_type_code)}
                        <HalfDayLine request={request} />
                      </td>
                      <td className={leaveTdClasses}>{dates.civil(request.start_date)}</td>
                      <td className={leaveTdClasses}>{dates.civil(request.end_date)}</td>
                      <td className={`${leaveTdClasses} tabular-nums`}>{formatDaysX100(requestX100(request))}</td>
                      <td className={leaveTdClasses}>
                        <LeaveStatusBadge status={request.status} />
                      </td>
                    </tr>
                  )),
                )}
              </tbody>
            </table>
          </TableRegion>
        </section>
      ) : null}

      <section aria-labelledby="leave-month-holidays" className="mt-6">
        <h2 id="leave-month-holidays" className="mb-3 text-base font-semibold">
          {t('calendar.holidays')}
        </h2>
        {holidays.state.status === 'failed' ? (
          <p className="text-sm text-muted-foreground">{t('calendar.holidaysFailed')}</p>
        ) : monthHolidays.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('calendar.noHolidays')}</p>
        ) : (
          <ul className="flex flex-col gap-1 text-sm">
            {monthHolidays.map((holiday) => (
              <li key={holiday.id}>
                <span className="font-medium">{pick(holiday.name_ar, holiday.name_en)}</span> — {holidayDates(holiday)}
                {holidayScope(holiday) === 'CHOSEN' ? <span className="text-muted-foreground"> {t('calendar.somePlaces')}</span> : null}
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}

function Legend() {
  const { t } = useLeaveTranslation();
  return (
    <ul className="mb-4 flex flex-wrap gap-4 text-xs text-muted-foreground" aria-label={t('calendar.legend')}>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-flex size-4 items-center justify-center rounded-badge border border-success-border bg-success-bg text-success-fg" aria-hidden="true">
          ●
        </span>
        {t('status.APPROVED')}
      </li>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-flex size-4 items-center justify-center rounded-badge border border-dashed border-info-border bg-info-bg text-info-fg" aria-hidden="true">
          ○
        </span>
        {t('status.PENDING')}
      </li>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-flex size-4 items-center justify-center rounded-badge border border-border text-muted-foreground" aria-hidden="true">
          {HALF_MARK}
        </span>
        {t('calendar.halfDay')}
      </li>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-block size-4 rounded-badge bg-muted" aria-hidden="true" />
        {t('calendar.offDay')}
      </li>
    </ul>
  );
}
