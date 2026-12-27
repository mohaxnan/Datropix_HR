import { ChevronLeftIcon, ChevronRightIcon, TreePalmIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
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
import { useOptionalSession } from '@/modules/auth/session';
import { HalfDayLine, useHalfDayText } from './HalfDayUi';
import { DAY_PARTS, requestX100 } from './halfDayModel';
import { DEFAULT_WEEKEND, formatDaysX100, monthDays, monthOf, monthRange, overlaps, shiftMonth, weekday } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { DayPart, Holiday, LeaveRequest } from './leaveTypes';
import { useEmployeeNames } from './LeaveBalancesPage';
import { LeaveStatusBadge, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { holidayScope, holidayStatus, holidaysByDay, touches } from './holidaysModel';
import { CalendarPanel, CalendarTabs, TeamCalendarOverlap } from './TeamCalendarOverlap';
import { type CalendarTab, dayCounts, loadCalendarView, saveCalendarView } from './teamCalendarModel';
import { useHolidayDates } from './useHolidayDates';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * The marks of a half-day leave in a day cell (T-0253, u880-3): the filled side is the half that is off, the first half
 * on the side reading starts from, so the two halves differ without a hover text. The border still says approved or
 * pending, the hidden words the half and its times; the legend names both marks.
 */
export function halfMark(part: DayPart, rtl: boolean): string {
  return (part === 'FIRST_HALF') !== rtl ? '◐' : '◑';
}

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

/**
 * `/leave/calendar` — who is off this month (approved, and pending shown apart), public holidays, weekends; how many
 * are off on each day, and who is off at the same time (T-0254 S5). The reader's tab is kept in this browser.
 */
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
  // The view of the signed-in person in this company; every change is remembered at once (in this browser only).
  const session = useOptionalSession()?.state;
  const who = session?.status === 'signed-in' ? session.session.membership_id : undefined;
  // The choice of this visit belongs to who made it: a session that arrives late, or changes, reads its own stored view.
  const [chosen, setChosen] = useState<{ who: string | undefined; tab: CalendarTab } | null>(null);
  const tab = chosen && chosen.who === who ? chosen.tab : loadCalendarView(who).tab;
  const chooseTab = (next: CalendarTab) => {
    setChosen({ who, tab: next });
    saveCalendarView(who, { tab: next });
  };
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

  // The counters and the overlaps are of what was loaded: a cut page or a failed pending list means there may be more.
  const incomplete = truncated || pending.state.status === 'failed';
  const counts = dayCounts(all, days);
  // What stands above both views, then the chosen one. The title and the month keep their place in every state of the page.
  const framed = (view: ReactNode) => (
    <>
      <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />
      {header}
      {truncated ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('calendar.truncated')}
        </InlineMessage>
      ) : null}
      {pending.state.status === 'failed' ? <p className="mb-2 text-sm text-muted-foreground">{t('calendar.pendingFailed')}</p> : null}
      <CalendarTabs value={tab} onChange={chooseTab} />
      <CalendarPanel tab={tab}>{view}</CalendarPanel>
    </>
  );

  if (tab === 'overlap') {
    return framed(
      <TeamCalendarOverlap requests={all} days={days} monthLabel={monthLabel} incomplete={incomplete} nameOf={nameOf} typeName={leaveTypes.name} />,
    );
  }

  return framed(
    <>
      <Legend rtl={locale === 'ar'} />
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
                    // q880-1: one waiting half makes the day waiting; only a day approved in all its parts looks approved.
                    const approvedLook = onDay.every((r) => r.status === 'APPROVED');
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
                              approvedLook
                                ? 'border-success-border bg-success-bg text-success-fg'
                                : 'border-dashed border-info-border bg-info-bg text-info-fg',
                            )}
                            title={onDay.map(tip).join(' / ')}
                          >
                            <span aria-hidden="true">{half ? halfMark(half.day_part, locale === 'ar') : approvedLook ? '●' : '○'}</span>
                            <span className="sr-only">{onDay.map(cellWords).join(' / ')}</span>
                          </span>
                        ) : null}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
            <tfoot className="border-t-2 border-border bg-muted text-muted-foreground">
              {(['approved', 'pending'] as const).map((kind) => (
                <tr key={kind} className="border-t border-border">
                  <th scope="row" className="sticky start-0 z-10 whitespace-nowrap bg-muted px-3 py-2 text-start font-medium">
                    {t(`calendar.count.${kind}`)}
                  </th>
                  {days.map((day) => {
                    const count = counts.get(day)?.[kind] ?? 0;
                    return (
                      <td key={day} className="px-0.5 py-2 text-center font-medium tabular-nums text-foreground">
                        {count === 0 ? null : incomplete ? (
                          <>
                            <span aria-hidden="true">{count}+</span>
                            <span className="sr-only">{t('calendar.count.atLeast', { n: count })}</span>
                          </>
                        ) : (
                          count
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tfoot>
          </table>
        </TableRegion>
      )}
      {rows.length > 0 ? (
        <p className="mt-2 text-xs text-muted-foreground">
          {t('calendar.count.note')}
          {incomplete ? ` ${t('calendar.count.incomplete')}` : null}
        </p>
      ) : null}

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
    </>,
  );
}

function Legend({ rtl }: { rtl: boolean }) {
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
      <li className="inline-flex flex-wrap items-center gap-1.5">
        <span>{t('calendar.halfDay')}</span>
        {DAY_PARTS.map((part) => (
          <span key={part} className="inline-flex items-center gap-1.5">
            <span className="inline-flex size-4 items-center justify-center rounded-badge border border-border text-muted-foreground" aria-hidden="true">
              {halfMark(part, rtl)}
            </span>
            {t(`half.part.${part}`)}
          </span>
        ))}
      </li>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-block size-4 rounded-badge bg-muted" aria-hidden="true" />
        {t('calendar.offDay')}
      </li>
    </ul>
  );
}
