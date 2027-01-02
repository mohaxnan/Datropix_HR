import { CalendarDaysIcon, CheckIcon, ChevronLeftIcon, ChevronRightIcon, CircleAlertIcon, FilterIcon, UserIcon } from 'lucide-react';
import { Popover, Tooltip } from 'radix-ui';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from '@/app/router';
import { type BadgeTone, badgeVariants } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { currentLocale } from '@/app/i18n';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { hasOwnGroups, isRenamedDefault } from '../payGroups/payGroupsModel';
import { isNobodyToPay, useGroupName, useDayLabel } from '../payGroups/PayGroupUi';
import { PAYROLL_PATHS } from '../paths';
import { RunPaymentState } from '../payments/paymentsUi';
import type { PayrollRun } from '../payrollTypes';
import type { useLegalEntities } from '../payrollUi';
import { stagesOf } from '../run/runPageModel';
import { maySkip } from '../skip/skipModel';
import { TrialBadge } from '../trial/TrialUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { GROUP_STATES, type GroupRow, type GroupState, type MonthSteps, type RowAlert, type RowStatus, type StepPeople, daysToPay, monthSteps, startOf, statusOf } from './landingModel';
import type { GroupTasks } from './useGroupTasks';

export const textLinkClasses = cn('cursor-pointer rounded-input underline underline-offset-4 hover:no-underline', focusRingClasses);
/** A panel beside its button; it opens outside the page and carries the payroll look itself. */
export const popoverClasses =
  'z-40 max-w-(--radix-popover-content-available-width) rounded-card border border-border bg-popover p-3 text-sm text-popover-foreground shadow-lg outline-none';

/** The default group carries the name of its legal entity, as on the run page; `beside`: what tells it from a group of the same name. */
export function useRowName(entities: ReturnType<typeof useLegalEntities>, groups: readonly PayGroup[]) {
  const groupName = useGroupName();
  return (group: PayGroup): { name: string; beside: string | null } => {
    const entity = entities.list.some(({ id }) => id === group.legal_entity_id) ? entities.name(group.legal_entity_id) : null;
    // A name the company chose for its default group is shown; else the legal entity says more than "main group" (q976-4).
    if (group.is_default && !isRenamedDefault(group)) return { name: entity ?? groupName(group), beside: entity && hasOwnGroups(groups, group.legal_entity_id) ? groupName(group) : null };
    return { name: groupName(group), beside: entities.list.length > 1 ? entity : null };
  };
}

/** The legal entities could not be read: two groups may then look the same, so nothing is started until they can be named. */
export function EntitiesFailure({ entities }: { entities: ReturnType<typeof useLegalEntities> }) {
  const { t } = usePayrollTranslation();
  const { state, reload } = entities.load;
  if (state.status !== 'failed') return null;
  return (
    <InlineMessage tone="danger" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
      <p className="min-w-0 flex-1 basis-60">{t(state.failure.kind === 'denied' ? 'landing.entities.denied' : 'landing.entities.failed')}</p>
      <Button type="button" variant="outline" className="max-md:h-11" onClick={reload}>
        {t('landing.retry')}
      </Button>
    </InlineMessage>
  );
}

const TONE: Record<RowStatus, BadgeTone> = {
  none: 'muted',
  missing: 'muted',
  preparing: 'muted',
  review: 'warning',
  toPay: 'success',
  confirmed: 'success',
  locked: 'success',
  skipped: 'muted',
};

/** How the month of a group stands, and whether its run is only a trial. */
export function StatusChips({ run, later = false }: { run: PayrollRun | null; later?: boolean }) {
  const { t } = usePayrollTranslation();
  const status = statusOf(run, later);
  return (
    <span className="inline-flex flex-wrap items-center gap-1.5">
      <span className={badgeVariants({ tone: TONE[status] })}>{t(`landing.status.${status}`)}</span>
      {run ? <TrialBadge run={run} /> : null}
    </span>
  );
}

/** The day the salaries of the month are transferred; nothing where the group has none. */
export function PayDate({ date }: { date: string | null | undefined }) {
  const { t } = usePayrollTranslation();
  const day = useDayLabel();
  return date ? <span className="block text-xs font-normal text-muted-foreground">{t('paySettings.payDay.on', { date: day(date) })}</span> : null;
}

/** The pay day is near, or over, and the month is not finished. */
export function PayDayChip({ row, payDate, month, today, employees }: { row: GroupRow; payDate: string | null; month: string; today: string; /** The people it pays; null = not known. */ employees: number | null }) {
  const { t } = usePayrollTranslation();
  const left = daysToPay(row, payDate, month, today, employees);
  if (left === null) return null;
  return <span className={badgeVariants({ tone: left < 0 ? 'danger' : left === 0 ? 'success' : 'warning' })}>{left === 0 ? t('landing.payDay.today') : t(left < 0 ? 'landing.payDay.late' : 'landing.payDay.left', { count: Math.abs(left) })}</span>;
}

/** What else is worth knowing of a run in a list: why its month was skipped, who is still due, whose pay needs a look. */
export function RunFacts({ run, withoutSheet = false, className }: { run: PayrollRun; /** It pays people whose attendance sheet is still not confirmed (T-0288). */ withoutSheet?: boolean; className?: string }) {
  const { t } = usePayrollTranslation();
  return (
    <span className={cn('flex flex-col gap-1 text-xs text-muted-foreground empty:hidden', className)}>
      {run.status === 'SKIPPED' && run.skip_reason ? (
        <span dir="auto" className="wrap-anywhere">
          <span className="sr-only">{t('skip.page.reason')}: </span>
          {run.skip_reason}
        </span>
      ) : null}
      {isNobodyToPay(run) ? (
        // No payment step (T-0250 S1): said in words, with no way to a payments page.
        <span>{t('groups.nobody.title')}</span>
      ) : run.payment?.state === 'NOT_TRACKED' ? (
        <RunPaymentState payment={run.payment} />
      ) : run.payment ? (
        <Link href={PAYROLL_PATHS.payments(run.id)} className={cn('w-fit max-md:inline-flex max-md:min-h-11 max-md:items-center', textLinkClasses)}>
          <span className="sr-only">{t('payments.open')}</span>{' '}
          {run.payment.state === 'DONE' ? t('payments.state.DONE') : <RunPaymentState payment={run.payment} />}
        </Link>
      ) : null}
      {withoutSheet ? <span className="text-warning-fg">{t('withoutSheet.chip')}</span> : null}
      {run.warning_count > 0 ? (
        <Link href={PAYROLL_PATHS.run(run.id)} className={cn('w-fit text-warning-fg max-md:inline-flex max-md:min-h-11 max-md:items-center', textLinkClasses)}>
          {t('landing.warnings', { count: run.warning_count })}
        </Link>
      ) : null}
    </span>
  );
}

/**
 * The earlier month that must be finished first, with the way to it and, where the server may take it, the skip of that
 * month (its own dialog asks for the reason). `id` describes the start button that waits for it.
 */
export function MonthAlert({ id, alert, group, name, month, tasks, ownPage = false, className }: { id: string; alert: RowAlert; group: PayGroup; name: string; month: string; tasks: GroupTasks; /** All runs of the group stand below already. */ ownPage?: boolean; className?: string }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const whose = (
    <>
      {' '}
      <span className="sr-only">({name})</span>
    </>
  );
  return (
    <div className={cn('flex flex-wrap items-center gap-x-3 gap-y-2 rounded-input border border-s-4 border-danger-fg bg-card py-2 ps-3 pe-2.5 text-control', className)}>
      <CircleAlertIcon className="size-4 shrink-0 text-danger-fg" aria-hidden="true" />
      <p id={id} className="min-w-0 flex-1 basis-60 font-semibold">
        {alert.kind === 'unfinished'
          ? t('landing.alert.unfinished', { open: monthLabel(alert.run.month), month: monthLabel(month) })
          : alert.kind === 'unrun'
            ? t('landing.alert.unrun', { open: monthLabel(alert.month) })
            : t('landing.alert.unknown', { month: monthLabel(month) })}
        {alert.kind === 'unrun' && alert.closed ? <span className="mt-1 block text-xs font-normal">{t('groups.unrun.laterRun', { month: monthLabel(alert.month) })}</span> : null}
        {alert.kind === 'unrun' && alert.more.length > 0 ? <span className="mt-1 block text-xs font-normal">{t('landing.alert.unrunMore', { months: alert.more.map(monthLabel).join(t('common.comma')) })}</span> : null}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        {ownPage ? null : (
          <Button asChild variant="outline" className="max-md:h-11">
            <Link href={PAYROLL_PATHS.groupRuns(group.id)}>
              {t('landing.alert.all')}
              {whose}
            </Link>
          </Button>
        )}
        {alert.kind === 'unknown' ? (
          <Button type="button" variant="ghost" className="max-md:h-11" onClick={tasks.retryMonths}>
            {t('landing.retry')}
            {whose}
          </Button>
        ) : alert.kind === 'unfinished' ? (
          tasks.mayManage(group) && maySkip(alert.run) ? (
            <Button type="button" variant="ghost" className="max-md:h-11" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'skip', run: alert.run })}>
              {t('landing.alert.skip')}
              {' '}
              <span className="sr-only">{monthLabel(alert.run.month)}</span>
              {whose}
            </Button>
          ) : null
        ) : alert.closed || !tasks.mayRun(group) ? null : (
          <Button type="button" variant="ghost" className="max-md:h-11" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'start', group, month: alert.month })}>
            {t('groups.unrun.create', { month: monthLabel(alert.month) })}
            {whose}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Starts the run of the month; it waits, and says for what, while an earlier month is open. Nothing where no run can be started. */
export function StartButton({ row, name, month, today, alertId, tasks }: { row: GroupRow; name: string; month: string; today: string; alertId: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const start = startOf(row, month, today);
  if (!tasks.mayRun(row.group) || (start !== 'open' && start !== 'blocked')) return null;
  const blocked = start === 'blocked';
  return (
    <Button
      type="button"
      className={cn('max-md:h-11', blocked ? 'cursor-default opacity-50 hover:bg-primary' : undefined)}
      aria-haspopup="dialog"
      // Not `disabled`: the keyboard reaches it, and the reason in the same row is read out.
      aria-disabled={blocked || undefined}
      aria-describedby={blocked ? alertId : undefined}
      onClick={() => (blocked ? undefined : tasks.open({ what: 'start', group: row.group, month }))}
    >
      {t('landing.start')} <span className="sr-only">({name})</span>
    </Button>
  );
}

/** The filters of the page behind one button, which says what is on. A state is offered while a group of the month has it. */
export function GroupFilter({ entity, entities, state, states, onChange }: { entity: string | null; entities: ReturnType<typeof useLegalEntities>; state: GroupState | null; states: readonly GroupState[]; onChange: (next: { entity: string | null; state: GroupState | null }) => void }) {
  const { t } = usePayrollTranslation();
  const on = [...(entity ? [entities.name(entity)] : []), ...(state ? [t(`landing.filter.states.${state}`)] : [])];
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <Button type="button" variant="outline" className={cn('max-md:h-11', on.length > 0 ? 'border-foreground font-semibold' : undefined)}>
          <FilterIcon aria-hidden="true" />
          {on.length > 0 ? t('landing.filter.on', { name: on.join(t('landing.health.join')) }) : t('landing.filter.button')}
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content data-theme-scope="payroll" align="start" sideOffset={6} collisionPadding={16} aria-label={t('landing.filter.button')} className={cn(popoverClasses, 'flex w-72 flex-col gap-3')}>
          {entities.list.length > 1 || entity ? (
            <Field label={t('landing.entity')}>
              {(control) => (
                <Select {...control} value={entity ?? ''} onChange={(event) => onChange({ entity: event.target.value || null, state })}>
                  <option value="">{t('runs.allEntities')}</option>
                  {entities.list.map(({ id }) => (
                    <option key={id} value={id}>
                      {entities.name(id)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          <Field label={t('landing.col.status')}>
            {(control) => (
              <Select {...control} value={state ?? ''} onChange={(event) => onChange({ entity, state: GROUP_STATES.find((item) => item === event.target.value) ?? null })}>
                <option value="">{t('landing.filter.anyState')}</option>
                {GROUP_STATES.filter((item) => item === state || states.includes(item)).map((item) => (
                  <option key={item} value={item}>
                    {t(`landing.filter.states.${item}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

const avatarClasses = 'relative flex size-9 items-center justify-center rounded-full bg-chip-neutral text-sm text-foreground';

/** Above the name of a step: whom it waits for, all names at a press. Without a name from the server a figure that says nothing. */
export function StepAvatar({ step, group }: { step: StepPeople | null; /** Tells the buttons of two rows apart. */ group: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  if (!step) {
    return (
      <span className={avatarClasses} aria-hidden="true">
        <UserIcon className="size-4.5 text-muted-foreground" />
      </span>
    );
  }
  const names = step.people.map((person) => ({ id: person.id, name: pick(person.full_name_ar, person.full_name_en || person.full_name_ar) }));
  const more = step.count - names.length;
  return (
    <TextPopover
      label={t('landing.waitsFor')}
      trigger={
        <button type="button" aria-label={`${t('landing.waitsFor')} (${group})`} className={cn(avatarClasses, 'cursor-pointer', focusRingClasses)}>
          <span aria-hidden="true">{[...names[0]!.name.trim()][0]}</span>
          {step.count > 1 ? (
            <span aria-hidden="true" className="absolute -end-2.5 -bottom-1 rounded-full border border-border bg-card px-1 text-xs leading-4 tabular-nums">
              <bdi dir="ltr">+{step.count - 1}</bdi>
            </span>
          ) : null}
        </button>
      }
    >
      <p className="mb-1 font-semibold">{t('landing.waitsFor')}</p>
      <ul>
        {names.map(({ id, name }) => (
          <li key={id}>{name}</li>
        ))}
        {more > 0 ? <li>{t('landing.waitsForMore', { n: more })}</li> : null}
      </ul>
    </TextPopover>
  );
}

/** Takes a skipped month back, where the server may take it. */
export function UnskipButton({ run, later, group, name, tasks }: { run: PayrollRun; /** A later month has its run. */ later: boolean; group: PayGroup; /** Tells the buttons of two rows apart. */ name: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  if (run.status !== 'SKIPPED' || later || !tasks.mayManage(group)) return null;
  return (
    <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'unskip', run })}>
      {t('skip.undo.button')} <span className="sr-only">({name})</span>
    </Button>
  );
}

const STEP_LOOK = { done: 'text-success-fg', current: 'font-semibold', todo: 'text-muted-foreground' } as const;

/** The name of the step a row is at; at a press all its steps, and how its attendance sheet stands where the server says it. */
export function StepName({ row, text, steps, group }: { row: GroupRow; text: string; steps: MonthSteps | null; /** Tells the buttons of two rows apart. */ group: string }) {
  const { t } = usePayrollTranslation();
  const stages = row.run ? stagesOf(row.run) : stagesOf({ status: 'DRAFT', payment: null }).map(({ stage }) => ({ stage, state: 'todo' as const }));
  return (
    <TextPopover
      label={t('landing.steps.title')}
      trigger={
        <button type="button" className={cn('text-sm font-medium', textLinkClasses)}>
          {text} <span className="sr-only">({group})</span>
        </button>
      }
    >
      <p className="mb-2 font-semibold">{t('landing.steps.title')}</p>
      <ol className="flex flex-col gap-2">
        {stages.map(({ stage, state }, index) => (
          <li key={stage} aria-current={state === 'current' ? 'step' : undefined} className={cn('flex items-center gap-2', STEP_LOOK[state])}>
            <span className="flex size-6 shrink-0 items-center justify-center rounded-full border border-current text-xs tabular-nums" aria-hidden="true">
              {state === 'done' ? <CheckIcon className="size-3.5" /> : index + 1}
            </span>
            {t(`runPage.stage.${stage}`)}
            {state === 'done' ? <span className="sr-only">{t('run.stepDone')}</span> : state === 'current' ? <span className="sr-only">{t('landing.steps.now')}</span> : null}
          </li>
        ))}
      </ol>
      {steps ? <p className="mt-3 border-t border-border pt-2 text-muted-foreground">{t(`landing.steps.attendance.${steps.attendance}`)}</p> : null}
    </TextPopover>
  );
}

/** The word of a button that shows only an icon, at pointer and at keyboard focus. */
export function IconHint({ text, children }: { text: string; children: ReactNode }) {
  return (
    <Tooltip.Provider delayDuration={150}>
      <Tooltip.Root>
        <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Content data-theme-scope="payroll" sideOffset={6} collisionPadding={16} className="z-50 rounded-input bg-primary px-2.5 py-1.5 text-xs text-primary-foreground shadow-lg">
            {text}
          </Tooltip.Content>
        </Tooltip.Portal>
      </Tooltip.Root>
    </Tooltip.Provider>
  );
}

/** One of two forms of the same list. */
export function FormSwitch<K extends string>({ label, value, options, onChange }: { label: string; value: K; options: ReadonlyArray<{ value: K; label: string }>; onChange: (next: K) => void }) {
  return (
    <div role="group" aria-label={label} className="inline-flex gap-0.5 rounded-card border border-border p-0.75">
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
          className={cn(
            'h-8 cursor-pointer rounded-input px-3 text-sm whitespace-nowrap max-md:h-11',
            focusRingClasses,
            option.value === value ? 'bg-primary font-semibold text-primary-foreground' : 'text-muted-foreground hover:text-foreground',
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** The month shown: one back, one on, or any month of a year. Never past the last month that has or may have a run. */
export function MonthSwitch({ month, today, runs, onChange }: { month: string; today: string; runs: readonly PayrollRun[]; onChange: (month: string) => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { previous, next, last } = monthSteps(month, runs, today);
  return (
    <div className="flex items-center gap-2">
      <Button type="button" variant="ghost" size="icon" aria-label={t('landing.month.previous')} onClick={() => onChange(previous)}>
        <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
      <Button type="button" variant="ghost" size="icon" aria-label={t('landing.month.next')} disabled={next === null} onClick={() => (next ? onChange(next) : undefined)}>
        <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
      <MonthPicker month={month} last={last} onChange={onChange} />
      <span className="sr-only" role="status">{monthLabel(month)}</span>
    </div>
  );
}

function MonthPicker({ month, last, onChange }: { month: string; last: string; onChange: (month: string) => void }) {
  const { t } = usePayrollTranslation();
  const { i18n } = useTranslation();
  const monthLabel = useMonthLabel();
  const [open, setOpen] = useState(false);
  const [year, setYear] = useState(() => Number(month.slice(0, 4)));
  const short = new Intl.DateTimeFormat(currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', { month: 'long', timeZone: 'UTC' });
  return (
    <Popover.Root
      open={open}
      onOpenChange={(next) => {
        setYear(Number(month.slice(0, 4)));
        setOpen(next);
      }}
    >
      <Popover.Trigger asChild>
        <Button type="button" variant="outline" className="font-semibold max-md:h-11">
          <CalendarDaysIcon aria-hidden="true" />
          <span className="sr-only">{t('landing.month.pick')}: </span>
          {monthLabel(month)}
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content data-theme-scope="payroll" align="start" sideOffset={6} collisionPadding={16} aria-label={t('landing.month.pick')} className={cn(popoverClasses, 'w-72')}>
          <div className="mb-2 flex items-center justify-between">
            <Button type="button" variant="ghost" size="icon" aria-label={t('landing.month.previousYear')} onClick={() => setYear(year - 1)}>
              <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
            </Button>
            <span className="font-semibold tabular-nums" aria-live="polite">{year}</span>
            <Button type="button" variant="ghost" size="icon" aria-label={t('landing.month.nextYear')} disabled={year >= Number(last.slice(0, 4))} onClick={() => setYear(year + 1)}>
              <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
            </Button>
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {Array.from({ length: 12 }, (_, index) => {
              const value = `${year}-${String(index + 1).padStart(2, '0')}`;
              return (
                <button
                  key={value}
                  type="button"
                  aria-pressed={value === month}
                  disabled={value > last}
                  onClick={() => {
                    setOpen(false);
                    onChange(value);
                  }}
                  className={cn(
                    'h-9 cursor-pointer rounded-badge max-md:h-11 disabled:cursor-default disabled:opacity-40',
                    focusRingClasses,
                    value === month ? 'bg-primary text-primary-foreground' : 'enabled:hover:bg-accent',
                  )}
                >
                  {short.format(new Date(`${value}-01T00:00:00Z`))}
                </button>
              );
            })}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** A short text beside its button. */
export function TextPopover({ label, trigger, children }: { label: string; trigger: ReactNode; children: ReactNode }) {
  return (
    <Popover.Root>
      <IconHint text={label}>
        <Popover.Trigger asChild>{trigger}</Popover.Trigger>
      </IconHint>
      <Popover.Portal>
        <Popover.Content data-theme-scope="payroll" align="center" sideOffset={6} collisionPadding={16} aria-label={label} className={popoverClasses}>
          {children}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** The days of a period in full, the first and the last. */
export function usePeriod() {
  const { t } = usePayrollTranslation();
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory';
  const say = (date: string, options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' }).format(new Date(`${date}T00:00:00Z`));
  return {
    full: ({ from, to }: { from: string; to: string }) =>
      t('runPage.period', { from: say(from, { day: '2-digit', month: 'long' }), to: say(to, { day: '2-digit', month: 'long', year: 'numeric' }) }),
    /** One day in full. */
    date: (date: string) => say(date, { day: 'numeric', month: 'long', year: 'numeric' }),
    /** One day without its year, which stands beside it. */
    dayMonth: (date: string) => say(date, { day: 'numeric', month: 'long' }),
    /** "01 - 31 December", or both months where the period crosses one. */
    short: (from: string, to: string) =>
      `${say(from, from.slice(0, 7) === to.slice(0, 7) ? { day: '2-digit' } : { day: '2-digit', month: 'long' })} - ${say(to, { day: '2-digit', month: 'long' })}`,
    /** Without the article, for the narrow head of a day. */
    weekday: (date: string) => say(date, { weekday: 'short' }).replace(/^ال/, ''),
    /** One letter, where a day has no room for the word. */
    weekdayLetter: (date: string) => say(date, { weekday: 'narrow' }),
    day: (date: string) => String(Number(date.slice(8))),
  };
}
