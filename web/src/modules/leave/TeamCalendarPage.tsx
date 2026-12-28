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
import { DAY_PARTS } from './halfDayModel';
import { DEFAULT_WEEKEND, formatDaysX100, monthDays, monthOf, monthRange, overlaps, shiftMonth, weekday } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { DayPart, Holiday, LeaveCalendarEntry } from './leaveTypes';
import { LeaveStatusBadge, leaveTdClasses, leaveThClasses } from './leaveUi';
import { holidayScope, holidayStatus, holidaysByDay, touches } from './holidaysModel';
import { CalendarPanel, CalendarTabs, TeamCalendarOverlap } from './TeamCalendarOverlap';
import { type CalendarTab, countsOn, dayCounts, holds, loadCalendarView, saveCalendarView } from './teamCalendarModel';
import { useHolidayDates } from './useHolidayDates';
import { useLeaveCalendar } from './useLeaveCalendar';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * The marks of a half-day leave in a day cell (T-0253, u880-3): the filled side is the half that is off, the first half
 * on the side reading starts from, so the two halves differ without a hover text. The border still says approved or
 * pending, the hidden words the half and its times; the legend names both marks.
 */
export function halfMark(part: DayPart, rtl: boolean): string {
  return (part === 'FIRST_HALF') !== rtl ? '◐' : '◑';
}

/** The mark of a day inside a leave that the leave does not count (the person's rest day, or a holiday). */
const NOT_COUNTED_MARK = '–';

/** The leaves that touch the month, one row per employee (sorted by name), each row's leaves by their first date. */
export function calendarRows(
  leaves: readonly LeaveCalendarEntry[],
  month: string,
  nameOf: (leave: LeaveCalendarEntry) => string,
): Array<{ employeeId: string; name: string; leaves: LeaveCalendarEntry[] }> {
  const { from, to } = monthRange(month);
  const byEmployee = new Map<string, LeaveCalendarEntry[]>();
  for (const leave of leaves) {
    if (!overlaps(leave, from, to)) continue;
    const list = byEmployee.get(leave.employee.id) ?? [];
    list.push(leave);
    byEmployee.set(leave.employee.id, list);
  }
  return [...byEmployee.entries()]
    .map(([employeeId, list]) => ({
      employeeId,
      name: nameOf(list[0]!),
      leaves: [...list].sort((a, b) => a.start_date.localeCompare(b.start_date) || a.request_id.localeCompare(b.request_id)),
    }))
    .sort((a, b) => a.name.localeCompare(b.name) || a.employeeId.localeCompare(b.employeeId));
}

/**
 * `/leave/calendar` — who is off in the month shown (approved, and pending shown apart), public holidays, weekends;
 * how many are off on each day, and who is off at the same time (T-0254 S5). It reads the calendar of the month
 * (`GET /v1/leave/calendar`, every page): the leave of everyone the reader's `leave.request.read` covers and his own,
 * with the names the server sends. The reader's tab is kept in this browser.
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
  const calendar = useLeaveCalendar(client, month);
  const holidays = useApiLoad(() => leaveApi.listHolidays(client, year), [client, year]);

  const monthLabel = new Intl.DateTimeFormat(locale === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', {
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(new Date(`${month}-01T00:00:00Z`));

  const title = <PageHeader title={t('calendar.title')} subtitle={t('calendar.subtitle')} />;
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
  // What stands above both views, then the chosen one. The title and the month keep their place in every state of the page.
  const framed = (view: ReactNode, warning: ReactNode = null) => (
    <>
      {title}
      {header}
      <p className="mb-4 text-sm text-muted-foreground">{t('calendar.reach')}</p>
      {warning}
      <CalendarTabs value={tab} onChange={chooseTab} />
      <CalendarPanel tab={tab}>{view}</CalendarPanel>
    </>
  );

  if (calendar.state.status === 'loading') {
    // A reader who has seen a month keeps the tabs while the next one loads; before that nothing says he may read.
    if (calendar.seen) return framed(<LoadingState lines={8} />);
    return (
      <>
        {title}
        {header}
        <LoadingState lines={8} />
      </>
    );
  }
  if (calendar.state.status === 'failed') {
    return (
      <>
        {title}
        {calendar.state.failure.kind === 'denied' ? null : header}
        <ApiFailureState failure={calendar.state.failure} onRetry={calendar.reload} />
      </>
    );
  }

  const all = calendar.state.items;
  // Not the whole month: more pages than the screen follows, or a later page did not load. Never shown as complete.
  const stopped = calendar.state.stopped;
  const incomplete = stopped !== null;
  const nameOf = (leave: LeaveCalendarEntry) => pick(leave.employee.full_name_ar, leave.employee.full_name_en);
  // The names of the type as sent: a private type the reader may not see arrives as the plain word already.
  const typeOf = (leave: LeaveCalendarEntry) => pick(leave.leave_type_name_ar, leave.leave_type_name_en);
  const rows = calendarRows(all, month, nameOf);
  const days = monthDays(month);
  const holidayList: Holiday[] = holidays.state.status === 'ready' ? holidays.state.data.items : [];
  // T-0254 S4: ranges; only CONFIRMED ones apply, and only a whole-company one greys a day for everybody.
  const monthSpan = monthRange(month);
  const holidayOn = holidaysByDay(holidayList, monthSpan.from, monthSpan.to).everyone;
  const monthHolidays = holidayList.filter((holiday) => holidayStatus(holiday) === 'CONFIRMED' && touches(holiday, monthSpan.from, monthSpan.to));

  const counts = dayCounts(all, days);
  const warning =
    stopped === 'FAILED' ? (
      <InlineMessage tone="warning" role="status" className="mb-4">
        <span className="flex flex-wrap items-center justify-between gap-2">
          <span>{t('calendar.pageFailed')}</span>
          <Button type="button" variant="outline" size="sm" onClick={calendar.reload}>
            {t('calendar.reload')}
          </Button>
        </span>
      </InlineMessage>
    ) : stopped === 'LIMIT' ? (
      <InlineMessage tone="warning" role="status" className="mb-4">
        {t('calendar.truncated')}
      </InlineMessage>
    ) : null;

  if (tab === 'overlap') {
    return framed(<TeamCalendarOverlap leaves={all} days={days} monthLabel={monthLabel} incomplete={incomplete} nameOf={nameOf} typeOf={typeOf} />, warning);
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
                    // Every leave whose dates hold the day, then those that count it (o-S5-4): a rest day or a holiday
                    // inside a leave is held but not counted, and shows as a lighter continuation, not as a day off.
                    const held = row.leaves.filter((leave) => holds(leave, day));
                    const counted = held.filter((leave) => countsOn(leave, day));
                    const inside = counted.length === 0;
                    // The two halves of one day are two requests (T-0253): the cell then reads as a whole day.
                    const half = counted.length === 1 ? (counted[0]!.half_day ?? null) : null;
                    const shown = inside ? held : counted;
                    // q880-1: one waiting half makes the day waiting; only a day approved in all its parts looks approved.
                    const approvedLook = shown.every((leave) => leave.status === 'APPROVED');
                    const cellWords = (leave: LeaveCalendarEntry) => {
                      const said = { day: dates.civil(day), type: typeOf(leave), status: t(`status.${leave.status}`) };
                      if (inside) return t('calendar.cellNotCounted', said);
                      return leave.half_day ? t('calendar.cellHalf', { ...said, part: halfText(leave.half_day) }) : t('calendar.cell', said);
                    };
                    const tip = (leave: LeaveCalendarEntry) =>
                      [typeOf(leave), inside ? t('calendar.notCountedShort') : leave.half_day ? halfText(leave.half_day) : null, t(`status.${leave.status}`)]
                        .filter(Boolean)
                        .join(' · ');
                    const off = DEFAULT_WEEKEND.includes(weekday(day)) || holidayOn.has(day);
                    return (
                      <td key={day} className={cn('h-8 p-0.5 text-center', off && 'bg-muted')}>
                        {shown.length > 0 ? (
                          <span
                            className={cn(
                              'flex h-full w-full items-center justify-center rounded-badge border',
                              approvedLook ? 'border-success-border text-success-fg' : 'border-dashed border-info-border text-info-fg',
                              !inside && (approvedLook ? 'bg-success-bg' : 'bg-info-bg'),
                            )}
                            title={shown.map(tip).join(' / ')}
                          >
                            <span aria-hidden="true">
                              {inside ? NOT_COUNTED_MARK : half ? halfMark(half.day_part, locale === 'ar') : approvedLook ? '●' : '○'}
                            </span>
                            <span className="sr-only">{shown.map(cellWords).join(' / ')}</span>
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
                  row.leaves.map((leave) => (
                    <tr key={leave.request_id} className="border-t border-border">
                      <th scope="row" className={leaveThClasses}>{row.name}</th>
                      <td className={leaveTdClasses}>
                        {typeOf(leave)}
                        <HalfDayLine request={leave} />
                      </td>
                      <td className={leaveTdClasses}>{dates.civil(leave.start_date)}</td>
                      <td className={leaveTdClasses}>{dates.civil(leave.end_date)}</td>
                      <td className={`${leaveTdClasses} tabular-nums`}>{formatDaysX100(leave.days_x100)}</td>
                      <td className={leaveTdClasses}>
                        <LeaveStatusBadge status={leave.status} />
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
    warning,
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
        <span className="inline-flex size-4 items-center justify-center rounded-badge border border-border text-muted-foreground" aria-hidden="true">
          {NOT_COUNTED_MARK}
        </span>
        {t('calendar.notCounted')}
      </li>
      <li className="inline-flex items-center gap-1.5">
        <span className="inline-block size-4 rounded-badge bg-muted" aria-hidden="true" />
        {t('calendar.offDay')}
      </li>
    </ul>
  );
}
