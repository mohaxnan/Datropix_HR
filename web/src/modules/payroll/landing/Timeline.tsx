import { UserXIcon, UsersIcon } from 'lucide-react';
import { useId } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type PayWindow, ownDaysOf } from '../payGroups/cutoffModel';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { AttendanceBar, ComingBar, CutoffChip } from './AttendanceDays';
import { GroupMenu } from './GroupMenu';
import { type GroupRow, type MonthSteps, type StepPeople, alertOf, barOf, byEntity, daysAfter, daysOf, daysToPay, employeesOf, isWeekend, monthStepsOf, monthsOver, periodOf, startOf, statusOf, stepPeopleOf } from './landingModel';
import { MonthAlert, PayDate, PayDayChip, RunFacts, StartButton, StatusChips, StepAvatar, StepName, UnskipButton, textLinkClasses, usePeriod } from './parts';
import type { GroupTasks } from './useGroupTasks';

declare module 'react' {
  interface CSSProperties {
    /** First and end grid line of the bar in `Track`. */
    '--from'?: string;
    '--to'?: string;
  }
}

type RowName = { name: string; beside: string | null };

/** The groups of a month over about six weeks: how each stands, the days it pays, and what comes next. On a phone the days are left out. */
export function Timeline({ rows, month, today, nameOf, entityName, stepPeople, steps, people, payDates, coming, withoutSheet, tasks }: { /** The days a run that is not started yet will count, by group. */ coming: ReadonlyMap<string, PayWindow>; withoutSheet: ReadonlySet<string>; rows: readonly GroupRow[]; month: string; today: string; nameOf: (row: GroupRow) => RowName; entityName: (id: string) => string; stepPeople: ReadonlyMap<string, StepPeople>; /** How the month stands in a group, as the server says it. */ steps: ReadonlyMap<string, MonthSteps>; /** The people of each group; null = not known. */ people: ReadonlyMap<string, number> | null; /** The day each group pays. */ payDates: ReadonlyMap<string, string>; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  const days = daysOf(month, today);
  return (
    <div role="region" aria-label={t('landing.timeline', { month: monthLabel(month) })} tabIndex={0} className={cn('overflow-x-auto rounded-card border border-border bg-card', focusRingClasses)}>
      <div className="md:min-w-248">
        <div aria-hidden="true" className="flex border-b border-border max-md:hidden">
          <div className="w-50 shrink-0 border-e border-border" />
          <div className="@container min-w-0 flex-1">
            <div className="grid grid-cols-43">
              {monthsOver(days).map(({ month: over, start, end }) => (
                // A month of a day or two has no room for its name: it is cut, the days still say where they are.
                <div key={over} style={{ '--from': `${start}`, '--to': `${end}` }} className={cn('col-start-(--from) col-end-(--to) row-start-1 flex h-7 min-w-0 items-center border-b border-border px-2 text-xs font-semibold', start > 1 ? 'border-s' : undefined)}>
                  <span className="truncate">{monthLabel(over)}</span>
                </div>
              ))}
              {days.map((day) => (
                <div key={day} className={cn('flex h-12 flex-col items-center justify-center gap-0.5 overflow-hidden', day === today ? 'rounded-input bg-primary text-primary-foreground' : undefined)}>
                  <span className={cn('scale-75 text-xs leading-none whitespace-nowrap', day === today ? undefined : 'text-muted-foreground')}>
                    <span className="@max-6xl:hidden">{period.weekday(day)}</span>
                    <span className="@6xl:hidden">{period.weekdayLetter(day)}</span>
                  </span>
                  <span className="text-xs font-semibold tabular-nums">{period.day(day)}</span>
                </div>
              ))}
            </div>
          </div>
          <div className="w-45 shrink-0 border-s border-border" />
        </div>
        {byEntity(rows).map(({ entity, rows: own }) => (
          <section key={entity} aria-label={entityName(entity)} className="border-border not-first:border-t">
            {entityName(entity) === '—' ? null : <h3 className="border-b border-border bg-muted px-3.5 py-2 text-control font-semibold">{entityName(entity)}</h3>}
            <ul className="divide-y divide-border">
              {own.map((row) => (
                <TimelineRow key={row.group.id} row={row} name={nameOf(row).name} beside={row.group.is_default ? nameOf(row).beside : null} month={month} today={today} days={days} payDate={row.run?.pay_date ?? payDates.get(row.group.id) ?? null} employees={employeesOf(row, people)} step={stepPeopleOf(row, month, today, stepPeople)} steps={monthStepsOf(row, steps)} coming={row.run ? null : (coming.get(row.group.id) ?? null)} withoutSheet={withoutSheet.has(row.group.id)} tasks={tasks} />
              ))}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

function TimelineRow({ row, name, beside, month, today, days, payDate, employees, step, steps, coming, withoutSheet, tasks }: { row: GroupRow; /** The days its run will count; null = it has a run, or they are not known. */ coming: PayWindow | null; month: string; today: string; days: readonly string[]; payDate: string | null; employees: number | null; /** Whom the step waits for. */ step: StepPeople | null; steps: MonthSteps | null; withoutSheet: boolean; tasks: GroupTasks } & RowName) {
  const { t } = usePayrollTranslation();
  const alertId = useId();
  const { group, run } = row;
  const alert = alertOf(row, month);
  const start = startOf(row, month, today);
  const status = statusOf(run, row.later);
  const stepName =
    run?.status === 'APPROVED'
      ? t('runPage.state.approved')
      : status === 'none' || status === 'preparing' || status === 'review' || status === 'toPay' || status === 'confirmed'
        ? t(`landing.step.${status}`)
        : null;
  return (
    <li className="relative flex max-md:flex-col md:min-h-40" data-group-row={group.id}>
      <div className="flex w-50 shrink-0 flex-col items-start gap-2 border-border px-3.5 py-3.5 max-md:w-full max-md:pe-14 md:border-e">
        <StatusChips run={run} later={row.later} />
        <h4 className="min-w-0 text-sm font-semibold wrap-anywhere">
          <Link href={PAYROLL_PATHS.groupRuns(group.id)} className={cn('max-md:inline-flex max-md:min-h-11 max-md:items-center', textLinkClasses)}>
            {name}
          </Link>
          {beside ? <span className="block text-xs font-normal text-muted-foreground">{beside}</span> : null}
        </h4>
        {run?.calculated_at ? <RunLinks run={run} group={name} name={name} tasks={tasks} /> : row.later || !group.active ? null : <PlannedLinks group={group} month={month} name={name} tasks={tasks} />}
        <CutoffChip run={run} group={group} name={name} tasks={tasks} />
        <p className="text-control">
          <span className="sr-only">{t('landing.net')}: </span>
          {run?.calculated_at ? <Sar halalas={run.net_total} unit /> : <span className="text-xs text-muted-foreground">{t('landing.noNet')}</span>}
        </p>
        <PayDate date={payDate} />
      </div>
      <div className="relative flex min-w-0 flex-1 flex-col justify-end">
        <Track days={days} row={row} coming={coming} month={month} today={today} daysLeft={daysToPay(row, payDate, month, today, employees)} text={t(steps?.collected && !run?.calculated_at && (status === 'none' || status === 'preparing') ? 'landing.bar.collected' : `landing.bar.${status}`)} />
        {/* After the lines of the days, or they would lie over it. */}
        {coming ? <ComingBar days={days} coming={coming} group={group} name={name} today={today} steps={steps} tasks={tasks} /> : null}
        {run ? <AttendanceBar days={days} run={run} group={group} name={name} today={today} steps={steps} tasks={tasks} /> : null}
        {alert ? <MonthAlert id={alertId} alert={alert} group={group} name={name} month={month} tasks={tasks} className={cn('relative m-1.5 max-md:mx-3.5', ownDaysOf(run) || coming ? 'md:mt-22' : 'md:mt-14')} /> : null}
      </div>
      <div className="flex w-45 shrink-0 flex-col items-center gap-2 border-border px-3 py-3.5 text-center max-md:w-full max-md:items-stretch md:border-s">
        <GroupMenu group={group} name={name} month={month} tasks={tasks} trial={start === 'open'} run={run} later={row.later} decides={step?.decides} className="absolute end-2 top-2.5 border border-border" />
        {stepName ? (
          <div className="flex flex-col items-center gap-1.5 max-md:hidden">
            <StepAvatar step={step} group={name} />
            <StepName row={row} text={stepName} steps={steps} group={name} />
          </div>
        ) : (
          // The rest keeps clear of the menu in the corner.
          <div className="h-9 max-md:hidden" />
        )}
        <PayDayChip row={row} payDate={payDate} month={month} today={today} employees={employees} />
        {run ? <RunFacts run={run} withoutSheet={withoutSheet} className="md:items-center" /> : null}
        {run && status === 'toPay' ? (
          // Locked: what is left is to pay it; its calculation is only read.
          <>
            <StepLink href={PAYROLL_PATHS.payments(run.id)} text={t('landing.payment')} name={name} />
            <StepLink href={PAYROLL_PATHS.run(run.id)} text={t('landing.calculation')} name={name} second />
          </>
        ) : run ? (
          <>
            <StepLink href={PAYROLL_PATHS.run(run.id)} text={t('landing.open')} name={name} />
            <UnskipButton run={run} later={row.later} group={group} name={name} tasks={tasks} />
          </>
        ) : (
          <StartButton row={row} name={name} month={month} today={today} alertId={alertId} tasks={tasks} />
        )}
      </div>
    </li>
  );
}

function StepLink({ href, text, name, second = false }: { href: string; text: string; name: string; /** Beside the next step. */ second?: boolean }) {
  return (
    <Button asChild variant={second ? 'outline' : 'default'} className="max-md:h-11">
      <Link href={href}>
        {text} <span className="sr-only">({name})</span>
      </Link>
    </Button>
  );
}

/** The same two before the first calculation: whom the group has in the month, and why nobody is known to be left out yet. */
function PlannedLinks({ group, month, name, tasks }: { group: PayGroup; month: string; name: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      {(['members', 'leftOutLater'] as const).map((what) => {
        const Icon = what === 'members' ? UsersIcon : UserXIcon;
        return (
          <button key={what} type="button" aria-haspopup="dialog" onClick={() => tasks.open({ what, group, month, name })} className={cn('inline-flex items-center gap-1.5 text-control max-md:min-h-11', textLinkClasses)}>
            <Icon className="size-4 shrink-0" aria-hidden="true" />
            {t(what === 'members' ? 'landing.people' : 'landing.leftOut')} <span className="sr-only">({name})</span>
          </button>
        );
      })}
    </>
  );
}

/** Who a calculated run pays and who it leaves out; before the calculation neither is known. */
export function RunLinks({ run, group, name, tasks, count = false }: { run: PayrollRun; group: string; /** Tells the links of two rows apart. */ name: string; tasks: GroupTasks; count?: boolean }) {
  const { t } = usePayrollTranslation();
  if (!run.calculated_at) return null;
  const linkClasses = cn('inline-flex items-center gap-1.5 text-control max-md:min-h-11', textLinkClasses);
  const whose = (
    <>
      {' '}
      <span className="sr-only">({name})</span>
    </>
  );
  return (
    <>
      <button type="button" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'people', run, name: group })} className={linkClasses}>
        <UsersIcon className="size-4 shrink-0" aria-hidden="true" />
        {count ? t('landing.peopleCount', { n: run.employee_count }) : t('landing.people')}
        {whose}
      </button>
      <button type="button" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'leftOut', run })} className={linkClasses}>
        <UserXIcon className="size-4 shrink-0" aria-hidden="true" />
        {t('landing.leftOut')}
        {whose}
      </button>
    </>
  );
}

const TRACK = {
  late: { edge: 'border-danger-border', fill: 'bg-chip-danger' },
  near: { edge: 'border-warning-border', fill: 'bg-chip-warning/70' },
  open: { edge: 'border-info-border', fill: 'bg-chip-info' },
  still: { edge: 'border-border', fill: 'bg-chip-neutral' },
} as const;

const FEW_DAYS = 9;

/** The bar of the days the run pays, over the days shown; a phone has no room for them and gets the words alone. */
function Track({ days, row, coming, month, text, daysLeft, today }: { /** Its attendance has the first line: the run comes after those days. */ coming: PayWindow | null; /** Days to the pay day; null = not near, or nothing to say. */ daysLeft: number | null; days: readonly string[]; row: GroupRow; month: string; text: string; today: string }) {
  const { t } = usePayrollTranslation();
  const period = usePeriod();
  const span = periodOf(row.run, month);
  const status = statusOf(row.run, row.later);
  // Its colour says how late it is, and blue that it is being worked on.
  const tone = daysLeft !== null && daysLeft < 0 ? 'late' : daysLeft !== null ? 'near' : status === 'preparing' || status === 'review' ? 'open' : 'still';
  const shown = coming ? daysAfter(days, coming.to) : span;
  const { start, end, starts, ends } = barOf(days, shown?.from ?? span.from, shown?.to ?? span.to);
  const few = coming !== null && end - start < FEW_DAYS;
  return (
    <>
      <p className="px-3.5 text-control md:sr-only">
        {text}. <span className="text-muted-foreground">{t('landing.period')}: {period.full(span)}</span>
      </p>
      <div aria-hidden="true" className="absolute inset-0 grid grid-cols-43 max-md:hidden">
        {days.map((day, index) => (
          <div key={day} data-today={day === today || undefined} className={cn(day === today ? 'border-s-2 border-foreground' : index > 0 ? 'border-s border-border' : undefined, isWeekend(day) ? 'bg-muted' : undefined)} />
        ))}
      </div>
      {shown ? (
        <div aria-hidden="true" className={cn('absolute inset-x-0 grid grid-cols-43 max-md:hidden', coming ? 'top-14' : 'top-5.5')}>
          <div
            style={{ '--from': `${start}`, '--to': `${end}` }}
            className={cn(
              'col-start-(--from) col-end-(--to) flex h-6.5 min-w-0 items-center justify-center overflow-hidden border-y bg-card text-xs text-foreground',
              TRACK[tone].edge,
              starts ? 'rounded-s-badge border-s' : undefined,
              ends ? 'rounded-e-badge border-e' : undefined,
            )}
          >
            <span className={cn('flex size-full items-center justify-center', few ? 'px-0.5' : 'px-2', TRACK[tone].fill)}>
              {/* A few days at the end have no room for the sentence: the word of the chip. */}
              <span className="truncate">{few ? t(`landing.status.${status}`) : text}</span>
            </span>
          </div>
        </div>
      ) : null}
    </>
  );
}
