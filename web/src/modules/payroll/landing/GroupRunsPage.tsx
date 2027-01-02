import { CalendarDaysIcon, ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, EyeIcon, FilterIcon, Undo2Icon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { useId, useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useTodayCivilDate } from '@/lib/date';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type PayGroup, hasLaterRun } from '../payGroups/payGroupsModel';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { Sar, useLegalEntities } from '../payrollUi';
import { pageCount, pageRows } from '../run/runPageModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { ownDaysOf } from '../payGroups/cutoffModel';
import { CutoffChip } from './AttendanceDays';
import { ExportMenu } from './ExportMenu';
import { bodyCell, headCell } from './GroupList';
import { GroupHeadMenu, GroupMenu, mayUnskip } from './GroupMenu';
import { useGroupPeople, useLandingData, useStepPeople, useUnrunMonths } from './landingData';
import { type GroupRow, NO_FILTER, RUNS_PER_PAGE, RUN_STATES, type RunsFilter, type StepPeople, alertOf, currentMonthOf, employeesOf, filterRuns, nextStartOf, rowOf, startOf, statusOf, stepPeopleOf } from './landingModel';
import { EntitiesFailure, IconHint, MonthAlert, PayDate, PayDayChip, RunFacts, StatusChips, TextPopover, UnskipButton, popoverClasses, usePeriod, useRowName } from './parts';
import { RunLinks } from './Timeline';
import { type GroupTasks, useGroupTasks } from './useGroupTasks';
import { RolesGate } from '../groupRights';

const NO_GROUPS: PayGroup[] = [];
const NO_RUNS: PayrollRun[] = [];

/** `/payroll/runs/groups/<group>`: the run to work on now, and every run the group has had. */
export function GroupRunsPage({ groupId }: { groupId: string }) {
  return (
    <RolesGate group={groupId}>
      <GroupRuns groupId={groupId} />
    </RolesGate>
  );
}

function GroupRuns({ groupId }: { groupId: string }) {
  const { t } = usePayrollTranslation();
  const today = useTodayCivilDate();
  const { state, reload } = useLandingData(groupId);
  const entities = useLegalEntities();
  const data = state.status === 'ready' ? state.data : null;
  const group = data?.groups.find(({ id }) => id === groupId) ?? null;
  const nameOf = useRowName(entities, data?.groups ?? NO_GROUPS);
  const month = currentMonthOf(data?.runs ?? NO_RUNS, today);
  const unrun = useUnrunMonths((data?.groups ?? NO_GROUPS).filter((item) => item.legal_entity_id === group?.legal_entity_id), month);
  const { people, payDates, withoutSheet } = useGroupPeople(month);
  const own = useMemo(() => (group ? [group] : NO_GROUPS), [group]);
  const steps = useStepPeople(own, month, unrun.states);
  const tasks = useGroupTasks({ data, entities, onChanged: () => { reload(); unrun.reload(); steps.reload(); }, retryMonths: unrun.reload });
  if (data && !group) return <NotFoundPage />;
  const { name, beside } = group ? nameOf(group) : { name: '', beside: null };
  return (
    <>
      <PageHeader
        path={[{ label: t('runPage.path'), href: PAYROLL_PATHS.runs }, ...(name ? [{ label: name }] : [])]}
        title={name ? t('landing.group.title', { group: name }) : t('landing.title')}
        subtitle={beside ?? undefined}
        actions={
          data ? (
            <>
              <OtherGroups groups={data.groups.filter(({ id, active }) => active && id !== groupId)} nameOf={nameOf} />
              {tasks.maySettings ? (
                <Button asChild variant="outline" className="max-md:h-11">
                  <Link href={PAYROLL_PATHS.payGroup(groupId)}>{t('landing.menu.settings')}</Link>
                </Button>
              ) : null}
              {group ? <GroupHeadMenu group={group} month={month} tasks={tasks} /> : null}
            </>
          ) : null
        }
      />
      <EntitiesFailure entities={entities} />
      <div className="mx-auto flex max-w-215 flex-col gap-8 pt-4">
        {state.status === 'loading' || entities.load.state.status === 'loading' ? (
          <LoadingState lines={6} />
        ) : state.status === 'failed' ? (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        ) : group ? (
          <>
            <CurrentRun stepPeople={steps.of} people={people} payDate={payDates.get(group.id) ?? null} withoutSheet={withoutSheet.has(group.id)} row={rowOf(group, state.data.runs, month, unrun.months.find(({ pay_group_id: id }) => id === group.id)?.month ?? null, unrun.failed.length > 0)} checking={unrun.loading} month={month} name={name} tasks={tasks} />
            <AllRuns group={group} runs={state.data.runs} tasks={tasks} />
          </>
        ) : null}
      </div>
      {tasks.dialogs}
    </>
  );
}

/** The way to the same page of another group; nothing where there is only this one. */
function OtherGroups({ groups, nameOf }: { groups: readonly PayGroup[]; nameOf: ReturnType<typeof useRowName> }) {
  const { t } = usePayrollTranslation();
  if (groups.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="outline" className="max-md:h-11">
          {t('landing.group.others')}
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="max-h-72 max-w-80 overflow-y-auto">
        {groups.map((group) => {
          const { name, beside } = nameOf(group);
          return (
            <DropdownMenuItem key={group.id} asChild>
              <Link href={PAYROLL_PATHS.groupRuns(group.id)}>
                <span className="min-w-0 wrap-anywhere whitespace-normal">
                  {name}
                  {beside ? <span className="block text-xs text-muted-foreground">{beside}</span> : null}
                </span>
              </Link>
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function CurrentRun({ row, stepPeople, people, payDate: groupPayDate, withoutSheet, checking, month, name, tasks }: { row: GroupRow; stepPeople: ReadonlyMap<string, StepPeople>; /** The people of each group; null = not known. */ people: ReadonlyMap<string, number> | null; /** The day the group pays, also without a run. */ payDate: string | null; withoutSheet: boolean; /** Whether an earlier month comes first is still being asked. */ checking: boolean; month: string; name: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const headingId = useId();
  const alertId = useId();
  const { group, run } = row;
  const alert = alertOf(row, month);
  const start = startOf(row, month, today);
  const payDate = run?.pay_date ?? groupPayDate;
  const next = tasks.mayRun(group) ? nextStartOf(row, month, today) : null;
  const toPay = !!run && statusOf(run) === 'toPay';
  return (
    <section aria-labelledby={headingId}>
      <h2 id={headingId} className="mb-2.5 text-base font-semibold">{t('landing.group.current')}</h2>
      <div className="flex flex-col gap-3 rounded-card border border-border bg-card px-5.5 py-4.5 max-md:px-3.5">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
          <StatusChips run={run} later={row.later} />
          <p className="font-semibold">{monthLabel(month)}</p>
          <PayDayChip row={row} payDate={payDate} month={month} today={today} employees={employeesOf(row, people)} />
          <span className="ms-auto flex flex-wrap items-center gap-x-4 gap-y-2">
            {run && toPay ? (
              // Locked: what is left is to pay it.
              <Button asChild className="max-md:h-11">
                <Link href={PAYROLL_PATHS.payments(run.id)}>{t('landing.payment')}</Link>
              </Button>
            ) : null}
            {next ? (
              // This month is finished; while it is not paid, its payment comes first.
              <Button type="button" variant={toPay ? 'outline' : 'default'} className="max-md:h-11" aria-haspopup="dialog" onClick={() => tasks.open({ what: 'start', group, month: next })}>
                {t('landing.group.startNext', { month: monthLabel(next) })}
              </Button>
            ) : null}
            {run ? <UnskipButton run={run} later={row.later} group={group} name={name} tasks={tasks} /> : null}
            {run ? (
              <Button asChild variant="outline" className="max-md:h-11">
                <Link href={PAYROLL_PATHS.run(run.id)}>{t('landing.group.go')}</Link>
              </Button>
            ) : tasks.mayRun(group) && start === 'open' ? (
              <Button type="button" className="max-md:h-11" aria-haspopup="dialog" disabled={checking} onClick={() => tasks.open({ what: 'start', group, month })}>
                {t('landing.start')}
              </Button>
            ) : null}
            <GroupMenu group={group} name={name} month={month} tasks={tasks} trial={start === 'open' && !checking} run={run} later={row.later} decides={stepPeopleOf(row, month, today, stepPeople)?.decides} ownPage />
          </span>
        </div>
        {run ? (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <RunLinks run={run} group={name} name={monthLabel(month)} tasks={tasks} count />
            <CutoffChip run={run} group={group} name={monthLabel(month)} tasks={tasks} />
            {run.calculated_at ? (
              <span className="text-control">
                <span className="sr-only">{t('landing.net')}: </span>
                <Sar halalas={run.net_total} unit />
              </span>
            ) : null}
            <PayDate date={payDate} />
            <RunFacts run={run} withoutSheet={withoutSheet} className="basis-full" />
          </div>
        ) : (
          <PayDate date={payDate} />
        )}
        {alert ? <MonthAlert id={alertId} alert={alert} group={group} name={name} month={month} tasks={tasks} ownPage /> : null}
      </div>
    </section>
  );
}

function AllRuns({ group, runs, tasks }: { group: PayGroup; runs: readonly PayrollRun[]; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  const headingId = useId();
  const [filter, setFilter] = useState<RunsFilter>(NO_FILTER);
  const [page, setPage] = useState(1);
  const found = filterRuns(runs, filter);
  const pages = pageCount(found.length, RUNS_PER_PAGE);
  const at = Math.min(page, pages);
  const shown = pageRows(found, RUNS_PER_PAGE, at);
  return (
    <section aria-labelledby={headingId}>
      <div className="mb-3 flex items-center justify-between gap-3">
        <h2 id={headingId} className="text-base font-semibold">{t('landing.group.all')}</h2>
        <RunsFilterButton filter={filter} onChange={(next) => { setFilter(next); setPage(1); }} />
      </div>
      {/* Said to a screen reader too: the filter takes rows away. */}
      <p role="status" className={shown.length === 0 ? 'rounded-card border border-border bg-card px-4 py-10 text-center text-sm text-muted-foreground' : 'sr-only'}>
        {shown.length === 0 ? t('landing.group.none') : t(`landing.group.filters.${filter.state}`)}
      </p>
      {shown.length === 0 ? null : (
        <TableRegion label={t('landing.group.all')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('landing.group.all')}</caption>
            <thead className="bg-muted">
              <tr>
                <th scope="col" className={headCell}>{t('landing.col.month')}</th>
                <th scope="col" className={headCell}>{t('landing.col.status')}</th>
                <th scope="col" className={headCell}>{t('landing.col.cutoff')}</th>
                <th scope="col" className={headCell}>{t('landing.col.total')}</th>
                <th scope="col" className={headCell}><span className="sr-only">{t('landing.col.actions')}</span></th>
              </tr>
            </thead>
            <tbody>
              {shown.map((run) => (
                <tr key={run.id} className="group h-14.5 border-t border-border">
                  <th scope="row" className={`${bodyCell} font-semibold whitespace-nowrap`}>
                    <span id={`run-month-${run.id}`}>{monthLabel(run.month)}</span>
                    <span className="block text-control font-normal text-muted-foreground">{period.short(run.period_start, run.period_end)}</span>
                  </th>
                  <td className={bodyCell}>
                    <StatusChips run={run} />
                    <RunFacts run={run} className="mt-1" />
                  </td>
                  <td className={`${bodyCell} whitespace-nowrap`}>{period.date((run.attendance_window ?? { to: run.period_end }).to)}</td>
                  <td className={`${bodyCell} whitespace-nowrap`}>{run.calculated_at ? <Sar halalas={run.net_total} unit /> : '—'}</td>
                  <td className={bodyCell}>
                    {/* A mouse sees them on the row it is on; a finger and the keyboard always reach them. */}
                    <span className="flex min-w-35 flex-wrap items-center justify-end gap-1 pointer-fine:opacity-0 pointer-fine:group-focus-within:opacity-100 pointer-fine:group-hover:opacity-100 pointer-fine:has-aria-expanded:opacity-100 pointer-fine:has-[[role=alert]]:opacity-100">
                      <IconHint text={t('landing.group.view')}>
                        <Button asChild variant="ghost" size="icon" className="max-md:size-11">
                          <Link href={PAYROLL_PATHS.run(run.id)} aria-label={t('landing.group.view')} aria-describedby={`run-month-${run.id}`}>
                            <EyeIcon aria-hidden="true" />
                          </Link>
                        </Button>
                      </IconHint>
                      <TextPopover
                        label={t('landing.period')}
                        trigger={
                          <Button type="button" variant="ghost" size="icon" className="max-md:size-11" aria-label={t('landing.period')} aria-describedby={`run-month-${run.id}`}>
                            <CalendarDaysIcon aria-hidden="true" />
                          </Button>
                        }
                      >
                        <p className="mb-1 font-semibold">{t('landing.period')}</p>
                        <p>{period.full({ from: run.period_start, to: run.period_end })}</p>
                        {ownDaysOf(run) ? (
                          <>
                            <p className="mt-2 mb-1 font-semibold">{t('landing.days.period')}</p>
                            <p>{period.full(ownDaysOf(run)!)}</p>
                          </>
                        ) : null}
                        <PayDate date={run.pay_date} />
                      </TextPopover>
                      {mayUnskip(run, hasLaterRun(runs, run.month), group, tasks) ? (
                        <IconHint text={t('skip.undo.button')}>
                          <Button type="button" variant="ghost" size="icon" className="max-md:size-11" aria-haspopup="dialog" aria-label={t('skip.undo.button')} aria-describedby={`run-month-${run.id}`} onClick={() => tasks.open({ what: 'unskip', run })}>
                            <Undo2Icon aria-hidden="true" />
                          </Button>
                        </IconHint>
                      ) : null}
                      <ExportMenu run={run} monthId={`run-month-${run.id}`} onBankFile={() => tasks.open({ what: 'bankFile', run })} />
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      {pages > 1 ? (
        <nav aria-label={t('runPage.pager.label')} className="mt-3 flex items-center justify-center gap-3 text-sm">
          {/* Not `disabled`: on the last page the button just pressed would lose the keyboard's place. */}
          <Button type="button" variant="ghost" size="icon" className="aria-disabled:opacity-50 max-md:size-11" aria-label={t('runPage.pager.previous')} aria-disabled={at === 1 || undefined} onClick={() => setPage(Math.max(1, at - 1))}>
            <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
          </Button>
          <span role="status" className="tabular-nums">
            <span aria-hidden="true"><bdi dir="ltr">{at} / {pages}</bdi></span>
            <span className="sr-only">{t('runPage.pager.page', { n: at })}</span>
          </span>
          <Button type="button" variant="ghost" size="icon" className="aria-disabled:opacity-50 max-md:size-11" aria-label={t('runPage.pager.next')} aria-disabled={at === pages || undefined} onClick={() => setPage(Math.min(pages, at + 1))}>
            <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
          </Button>
        </nav>
      ) : null}
    </section>
  );
}

/** The runs by the word of their state and by month; what is chosen counts at once. */
function RunsFilterButton({ filter, onChange }: { filter: RunsFilter; onChange: (next: RunsFilter) => void }) {
  const { t } = usePayrollTranslation();
  const on = filter.state !== 'all' || filter.from !== '' || filter.to !== '';
  const reversed = filter.from !== '' && filter.to !== '' && filter.to < filter.from;
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <Button type="button" variant="outline" size="icon" className={cn('size-8.5 max-md:size-11', on ? 'border-2 border-foreground' : undefined)} aria-label={on ? `${t('landing.group.filter')}: ${t('landing.group.filterOn')}` : t('landing.group.filter')}>
          <FilterIcon aria-hidden="true" />
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content data-theme-scope="payroll" align="end" sideOffset={6} collisionPadding={16} aria-label={t('landing.group.filter')} className={cn(popoverClasses, 'flex w-72 flex-col gap-3')}>
          <Field label={t('landing.col.status')}>
            {(control) => (
              <Select {...control} value={filter.state} onChange={({ target }) => onChange({ ...filter, state: RUN_STATES.find((item) => item === target.value) ?? 'all' })}>
                {RUN_STATES.map((item) => (
                  <option key={item} value={item}>
                    {t(`landing.group.filters.${item}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('landing.group.filterFrom')}>{(control) => <Input {...control} type="month" value={filter.from} onChange={({ target }) => onChange({ ...filter, from: target.value })} />}</Field>
          <Field label={t('landing.group.filterTo')} error={reversed ? t('landing.group.filterOrder') : undefined}>
            {(control) => <Input {...control} type="month" value={filter.to} onChange={({ target }) => onChange({ ...filter, to: target.value })} />}
          </Field>
          {on ? (
            <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => onChange(NO_FILTER)}>
              {t('landing.group.filterClear')}
            </Button>
          ) : null}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
