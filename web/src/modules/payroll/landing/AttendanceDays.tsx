import { CalendarRangeIcon, HourglassIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { PERMISSION } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useRecordRights } from '../groupRights';
import { type AttendanceDays, ownDaysOf, windowDays } from '../payGroups/cutoffModel';
import type { PayGroup } from '../payGroups/payGroupsModel';
import type { PayrollRun } from '../payrollTypes';
import { runSheetPath } from '../sheetLinks';
import { usePayrollTranslation } from '../usePayrollTranslation';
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

/** The second bar of a run: the days whose attendance it counts, with what can be done about them. Nothing where they are those of its month. */
export function AttendanceBar({ days, run, group, name, today, steps, tasks }: { /** The days shown. */ days: readonly string[]; run: PayrollRun; group: PayGroup; name: string; today: string; steps: MonthSteps | null; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const period = usePeriod();
  const mayOpen = useRecordRights().can(PERMISSION.timeAttendanceRead);
  const own = ownDaysOf(run);
  if (!own) return null;
  const state = daysStateOf(run, own, today, steps);
  const text = t(`landing.days.${state}`);
  const { start, end, starts, ends } = barOf(days, own.from, own.to);
  const range = period.full(own);
  const change = tasks.mayWindow(group, run);
  return (
    <>
      <p className="px-3.5 text-control md:hidden">
        {state === 'period' ? null : `${text}. `}<span className="text-muted-foreground">{t('landing.days.period')}: {range}</span>
      </p>
      {end > start ? (
        <div className="absolute inset-x-0 top-14 grid grid-cols-28 max-md:hidden">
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
              <Popover.Content data-theme-scope="payroll" align="center" sideOffset={6} collisionPadding={16} aria-label={t('landing.days.period')} className={popoverClasses}>
                <p className="mb-1 font-semibold">{t('landing.days.period')}</p>
                <p>{range}</p>
                <p className="text-muted-foreground">
                  {t('paySettings.cutoff.days', { count: windowDays(own.from, own.to) })} · {text}
                </p>
                {change || mayOpen ? (
                  <div className="mt-3 flex flex-wrap gap-2">
                    {change ? (
                      <Popover.Close asChild>
                        <Button type="button" variant="outline" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'window', group, month: run.month })}>
                          <CalendarRangeIcon aria-hidden="true" />
                          {t('landing.days.change')}
                        </Button>
                      </Popover.Close>
                    ) : null}
                    {mayOpen ? (
                      <Button asChild variant="outline">
                        <Link href={runSheetPath(run)}>{t('landing.days.sheet')}</Link>
                      </Button>
                    ) : null}
                  </div>
                ) : null}
              </Popover.Content>
            </Popover.Portal>
          </Popover.Root>
        </div>
      ) : null}
    </>
  );
}
