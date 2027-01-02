import { CalendarRangeIcon, HourglassIcon, XIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { useId } from 'react';
import { Link } from '@/app/router';
import { badgeVariants } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { PERMISSION } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { TIME_PATHS } from '@/modules/time/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useRecordRights } from '../groupRights';
import { type AttendanceDays, type PayWindow, isCalendarMonth, ownDaysOf, windowDays } from '../payGroups/cutoffModel';
import type { PayGroup } from '../payGroups/payGroupsModel';
import type { PayrollRun } from '../payrollTypes';
import { runSheetPath } from '../sheetLinks';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { type MonthSteps, barOf } from './landingModel';
import { popoverClasses, textLinkClasses, usePeriod } from './parts';
import type { GroupTasks } from './useGroupTasks';

/** How the attendance of a period stands: its days still run, its sheet is confirmed, or neither is known. */
export type DaysState = 'collecting' | 'collected' | 'period';

/** Only what the server says: a confirmed sheet is its word, and days that are not over are still collected. */
export const daysStateOf = (run: Pick<PayrollRun, 'status'>, { to }: AttendanceDays, today: string, steps: MonthSteps | null): DaysState =>
  steps?.attendance === 'DONE' ? 'collected' : today <= to && (run.status === 'DRAFT' || run.status === 'CALCULATED') ? 'collecting' : 'period';

/** "Cut-off date 25 December" of a run that counts other days than its month; it opens the change of this month alone where that is offered. */
export function CutoffChip({ run, group, name, tasks }: { run: PayrollRun | null; group: PayGroup; /** Tells the buttons of two rows apart. */ name: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const period = usePeriod();
  const days = ownDaysOf(run);
  if (!run || !days) return null;
  const text = (
    <>
      <HourglassIcon className="size-4 shrink-0" aria-hidden="true" />
      {t('landing.cutoff', { date: period.dayMonth(days.to) })}
    </>
  );
  const classes = 'inline-flex items-center gap-1.5 text-control max-md:min-h-11';
  if (!tasks.mayWindow(group, run)) return <span className={classes}>{text}</span>;
  return (
    <button type="button" aria-haspopup="dialog" className={cn(classes, textLinkClasses)} onClick={() => tasks.open({ what: 'window', group, month: run.month })}>
      {text} <span className="sr-only">({name})</span>
    </button>
  );
}

/** The bar of the days whose attendance a run counts: the second one of a run, where they are not those of its month. */
export function AttendanceBar({ days, run, group, name, today, steps, tasks }: { /** The days shown. */ days: readonly string[]; run: PayrollRun; group: PayGroup; name: string; today: string; steps: MonthSteps | null; tasks: GroupTasks }) {
  const own = ownDaysOf(run);
  if (!own) return null;
  return <DaysBar days={days} period={own} month={run.month} state={daysStateOf(run, own, today, steps)} group={group} name={name} today={today} sheet={runSheetPath(run)} mayChange={tasks.mayWindow(group, run)} tasks={tasks} className="top-14" />;
}

/** The same before the run is started, in the first place: its data is collected already (T-0278). */
export function ComingBar({ days, coming, group, name, today, steps, tasks }: { days: readonly string[]; coming: PayWindow; group: PayGroup; name: string; today: string; steps: MonthSteps | null; tasks: GroupTasks }) {
  const state: DaysState = steps?.attendance === 'DONE' ? 'collected' : coming.from <= today && today <= coming.to ? 'collecting' : 'period';
  const sheet = TIME_PATHS.sheet(group.legal_entity_id, coming.month, isCalendarMonth(coming) ? null : group.id);
  return <DaysBar days={days} period={coming} month={coming.month} state={state} group={group} name={name} today={today} sheet={sheet} mayChange={tasks.mayWindow(group, null)} tasks={tasks} takesAttendance className="top-5.5" />;
}

function DaysBar({ days, period: own, month, state, group, name, today, sheet, mayChange, tasks, takesAttendance = false, className }: { days: readonly string[]; period: Pick<AttendanceDays, 'from' | 'to'>; month: string; state: DaysState; group: PayGroup; name: string; today: string; /** The address of their attendance sheet. */ sheet: string; mayChange: boolean; tasks: GroupTasks; /** Known to be so; an existing run keeps the source it was opened with, and the page is not told which. */ takesAttendance?: boolean; /** In which line of the row it stands. */ className: string }) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  const noSheet = useId();
  const mayOpen = useRecordRights().can(PERMISSION.timeAttendanceRead);
  const text = t(`landing.days.${state}`);
  const { start, end, starts, ends } = barOf(days, own.from, own.to);
  const range = period.full(own);
  const closed = !mayOpen ? words('timeline.sheetDenied') : today < own.from ? words('timeline.sheetEarly') : null;
  // None of them is in sight: a bar at the edge would say that one is.
  const seen = own.from <= days.at(-1)! && own.to >= days[0]!;
  return (
    <>
      <p className="px-3.5 text-control md:hidden">
        {state === 'period' ? null : `${text}. `}<span className="text-muted-foreground">{t('landing.days.period')}: {range}</span>
      </p>
      {seen ? (
        <div className={cn('absolute inset-x-0 grid grid-cols-43 max-md:hidden', className)}>
          <Popover.Root>
            <Popover.Trigger asChild>
              <button
                type="button"
                style={{ '--from': `${start}`, '--to': `${end}` }}
                aria-label={`${t('landing.days.period')}: ${range}. ${text} (${name})`}
                className={cn(
                  'col-start-(--from) col-end-(--to) flex h-6.5 min-w-0 cursor-pointer items-center justify-center overflow-hidden border-y px-2 text-xs text-foreground',
                  state === 'collecting' ? 'border-info-border bg-chip-info' : 'border-border bg-chip-neutral',
                  starts ? 'rounded-s-badge border-s' : undefined,
                  ends ? 'rounded-e-badge border-e' : undefined,
                  focusRingClasses,
                )}
              >
                <span className="truncate">{text}</span>
              </button>
            </Popover.Trigger>
            <Popover.Portal>
              <Popover.Content data-theme-scope="payroll" align="center" sideOffset={6} collisionPadding={16} aria-label={t('landing.days.period')} className={cn(popoverClasses, 'w-88')}>
                <div className="flex items-start justify-between gap-2">
                  <p className="min-w-0 pt-1">
                    <span className="font-semibold">{t('landing.days.period')}</span> <span className="text-muted-foreground">{range}</span>
                  </p>
                  <Popover.Close aria-label={words('timeline.close')} className={cn('inline-flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-input hover:bg-accent', focusRingClasses)}>
                    <XIcon className="size-4" aria-hidden="true" />
                  </Popover.Close>
                </div>
                <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1">
                  <span className={cn(badgeVariants({ tone: 'muted' }), 'gap-1')}>
                    <HourglassIcon className="size-3.5 shrink-0" aria-hidden="true" />
                    {words('timeline.cutoff', { date: period.dayMonth(own.to) })}
                  </span>
                  <span className="text-muted-foreground">
                    {t('paySettings.cutoff.days', { count: windowDays(own.from, own.to) })} · {text}
                  </span>
                </p>
                <p className="mt-2">{words(takesAttendance ? 'timeline.counted' : 'timeline.countedIf', { date: period.dayMonth(own.to), month: monthLabel(month) })}</p>
                <div className="mt-3 flex flex-wrap gap-2">
                  {mayChange ? (
                    <Popover.Close asChild>
                      <Button type="button" variant="outline" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'window', group, month })}>
                        <CalendarRangeIcon aria-hidden="true" />
                        {t('landing.days.change')}
                      </Button>
                    </Popover.Close>
                  ) : null}
                  {closed ? (
                    <Button type="button" variant="outline" aria-disabled="true" aria-describedby={noSheet} className="cursor-default opacity-50">
                      {t('landing.days.sheet')}
                    </Button>
                  ) : (
                    <Button asChild variant="outline">
                      <Link href={sheet}>{t('landing.days.sheet')}</Link>
                    </Button>
                  )}
                </div>
                {closed ? (
                  <p id={noSheet} className="mt-1.5 text-xs text-muted-foreground">
                    {closed}
                  </p>
                ) : null}
              </Popover.Content>
            </Popover.Portal>
          </Popover.Root>
        </div>
      ) : null}
    </>
  );
}
