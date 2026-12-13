import { addDays } from '@datropix/date-utils';
import { CalendarClockIcon, CalendarOffIcon, UserXIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { scheduleApi } from '@/modules/time/scheduleApi';
import { cellKind, clock12, isoWeekday } from '@/modules/time/scheduleModel';
import type { ScheduleDay } from '@/modules/time/scheduleTypes';
import { PatternSwatch, useClock, useDayText, useHours } from '@/modules/time/scheduleUi';
import { useScheduleTranslation } from '@/modules/time/useScheduleTranslation';
import { MeCard } from './meUi';
import { ME_PATHS } from './paths';

type Range = 'two_weeks' | 'month';

/** The last day of the range: 14 days from today, or the end of this month (at least today). */
export function scheduleRangeEnd(range: Range, today: string): string {
  if (range === 'two_weeks') return addDays(today, 13);
  const [year, month] = today.split('-').map(Number) as [number, number];
  const last = new Date(Date.UTC(year, month, 0)).getUTCDate();
  return `${today.slice(0, 7)}-${String(last).padStart(2, '0')}`;
}

/** `/me/schedule` — the employee's PUBLISHED schedule (never drafts), phone first (spec ux/07 §7). */
export function MySchedulePage() {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [range, setRange] = useState<Range>('two_weeks');
  const to = scheduleRangeEnd(range, today);
  const schedule = useApiLoad(() => scheduleApi.mySchedule(client, today, to), [client, today, to]);

  const header = (
    <PageHeader
      title={t('myschedule.title')}
      subtitle={t('myschedule.subtitle')}
      actions={
        <div className="w-full sm:w-56">
          <Field label={t('myschedule.range.label')}>
            {(control) => (
              <Select {...control} name="range" value={range} onChange={(event) => setRange(event.target.value as Range)}>
                <option value="two_weeks">{t('myschedule.range.two_weeks')}</option>
                <option value="month">{t('myschedule.range.month')}</option>
              </Select>
            )}
          </Field>
        </div>
      }
    />
  );

  if (schedule.state.status === 'loading') {
    return (
      <>
        {header}
        <LoadingState lines={6} />
      </>
    );
  }
  if (schedule.state.status === 'failed') {
    const failure = schedule.state.failure;
    return (
      <>
        {header}
        {failure.code === 'NOT_LINKED' || failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={UserXIcon} title={t('myschedule.notLinkedTitle')} description={t('myschedule.notLinked')} />
        ) : (
          <ApiFailureState failure={failure} onRetry={schedule.reload} />
        )}
      </>
    );
  }
  const days = schedule.state.data.days;
  const todayDay = days.find((day) => day.date === today);
  const rest = days.filter((day) => day.date !== today);

  return (
    <>
      {header}
      {days.every((day) => day.source === 'NONE' && !day.holiday && !day.leave) ? (
        <EmptyState icon={CalendarOffIcon} title={t('myschedule.noneTitle')} description={t('myschedule.none')} />
      ) : (
        <div className="mx-auto flex w-full max-w-xl flex-col gap-4">
          {todayDay ? <TodayCard day={todayDay} /> : null}
          <section aria-label={t('myschedule.listCaption')} className="rounded-card border border-border bg-card">
            <ul className="divide-y divide-border">
              {rest.map((day) => (
                <ScheduleLine key={day.date} day={day} />
              ))}
            </ul>
          </section>
        </div>
      )}
    </>
  );
}

function useDayHeading() {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  return (date: string) => `${t(`weekday.${isoWeekday(date)}`)} ${dates.civil(date)}`;
}

/** What the employee must do that day, in words (+ the note HR wrote). */
function DayDetails({ day, large = false }: { day: ScheduleDay; large?: boolean }) {
  const { t } = useScheduleTranslation();
  const dayText = useDayText();
  const clock = useClock();
  const hours = useHours();
  const kind = cellKind(day);
  const scheduled = kind === 'pattern' || kind === 'temp' || kind === 'open';
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <p className={cn('flex flex-wrap items-center gap-2', large ? 'text-lg font-semibold' : 'font-medium', !scheduled && 'text-muted-foreground')}>
        {scheduled ? <PatternSwatch color={day.color} /> : null}
        {kind === 'temp' ? <span aria-hidden="true">◆</span> : null}
        <span>{dayText(day)}</span>
      </p>
      {scheduled && kind !== 'open' && day.periods.length > 0 ? <p className="tabular-nums">{clock.periods(day.periods)}</p> : null}
      {kind === 'open' ? <p>{t('myschedule.open', { hours: hours(day.open_required_minutes ?? 0) })}</p> : null}
      {large && scheduled && kind !== 'open' && day.late_grace_minutes !== null ? (
        <p className="text-sm text-muted-foreground">
          {day.check_in_opens_before !== null && day.periods[0]
            ? t('myschedule.grace', {
                minutes: t('common.minutes', { n: day.late_grace_minutes }),
                time: clock12(punchFrom(day.periods[0].start_time, day.check_in_opens_before), t('common.am'), t('common.pm')),
              })
            : t('myschedule.graceOnly', { minutes: t('common.minutes', { n: day.late_grace_minutes }) })}
        </p>
      ) : null}
      {day.ramadan ? <p className="text-xs text-muted-foreground">{t('myschedule.ramadan')}</p> : null}
      {day.exempt ? <p className="text-xs text-muted-foreground">{t('myschedule.exempt')}</p> : null}
      {day.note ? <p className="text-sm">{t('myschedule.note', { note: day.note })}</p> : null}
    </div>
  );
}

/** `HH:MM` minus N minutes (wrapping past midnight). */
function punchFrom(start: string, minutesBefore: number): string {
  const [h, m] = start.split(':').map(Number) as [number, number];
  const total = (((h * 60 + m - minutesBefore) % 1440) + 1440) % 1440;
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`;
}

function TodayCard({ day }: { day: ScheduleDay }) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  return (
    <section aria-labelledby="my-schedule-today" className="rounded-card border border-primary bg-card p-4">
      <h2 id="my-schedule-today" className="mb-2 text-sm font-medium text-muted-foreground">
        {t('myschedule.today', { date: `${t(`weekday.${isoWeekday(day.date)}`)} ${dates.civil(day.date)}` })}
      </h2>
      <DayDetails day={day} large />
    </section>
  );
}

function ScheduleLine({ day }: { day: ScheduleDay }) {
  const heading = useDayHeading();
  return (
    <li className="flex flex-col gap-1 px-4 py-3 sm:flex-row sm:gap-4">
      <span className="text-sm text-muted-foreground sm:w-44 sm:shrink-0">{heading(day.date)}</span>
      <DayDetails day={day} />
    </li>
  );
}

/**
 * Home card «دوامي»: today and the next two days. Hidden when the caller may not read his schedule (403) or is not linked (404);
 * a failure is shown in the card with a retry, never silently.
 */
export function MyScheduleCard() {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const heading = useDayHeading();
  const schedule = useApiLoad(() => scheduleApi.mySchedule(client, today, addDays(today, 2)), [client, today]);
  const failed = schedule.state.status === 'failed' ? schedule.state.failure : null;
  // 403 = no read on the own schedule; 404 = not linked to an employee (contract): no card, like a null summary section.
  if (failed && (failed.kind === 'denied' || failed.code === 'NOT_LINKED' || failed.code === 'NOT_FOUND')) {
    return null;
  }
  return (
    <MeCard id="schedule" title={t('myschedule.card.title')} icon={CalendarClockIcon} footer={{ href: ME_PATHS.schedule, label: t('myschedule.card.open') }}>
      {schedule.state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : schedule.state.status === 'failed' ? (
        <ApiFailureState failure={schedule.state.failure} onRetry={schedule.reload} headingLevel={3} />
      ) : schedule.state.data.days.every((day) => day.source === 'NONE' && !day.holiday && !day.leave) ? (
        <p className="text-sm text-muted-foreground">{t('myschedule.none')}</p>
      ) : (
        <ul className="flex flex-col divide-y divide-border">
          {schedule.state.data.days.map((day, index) => (
            <li key={day.date} className="flex flex-col gap-1 py-2 first:pt-0 last:pb-0">
              <span className="text-xs text-muted-foreground">
                {index === 0
                  ? t('myschedule.today', { date: heading(day.date) })
                  : index === 1
                    ? `${t('myschedule.card.tomorrow')} · ${heading(day.date)}`
                    : heading(day.date)}
              </span>
              <DayDetails day={day} large={index === 0} />
            </li>
          ))}
        </ul>
      )}
    </MeCard>
  );
}
