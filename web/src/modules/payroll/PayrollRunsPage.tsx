import { BanknoteIcon, SearchIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import { monthOf } from '@/modules/leave/leaveModel';
import { normalize } from '@/modules/settings/settingsSearch';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useDeletedRun } from './DeleteRun';
import { EmployeeMatches, useEmployeeMatches } from './landing/EmployeeMatches';
import { GroupList } from './landing/GroupList';
import { useComingWindows, useGroupPeople, useLandingData } from './landing/landingData';
import { GROUP_STATES, type GroupRow, type GroupState, employeesIn, hasState, mayBeLate, readGroupState, rowsOf, storedHealth, unrunUnread } from './landing/landingModel';
import { EntitiesFailure, FormSwitch, GroupFilter, MonthSwitch, useRowName } from './landing/parts';
import { Timeline } from './landing/Timeline';
import { useGroupTasks } from './landing/useGroupTasks';
import { MonthCard } from './MonthCard';
import type { PayGroup } from './payGroups/payGroupsModel';
import { PAYROLL_PATHS, readRunsQuery } from './paths';
import type { PayrollRun } from './payrollTypes';
import { useLegalEntities } from './payrollUi';
import { LateLeaveLine } from './lateLeave/LateLeaveParts';
import { UnderpaidSickLine } from './UnderpaidSickLeave';
import { usePayrollTranslation } from './usePayrollTranslation';
import { usePayrunTranslation } from './usePayrunTranslation';
import { WaitingMoneyLines } from './waiting/OpenSalaries';
import { RolesGate, useGroupRights } from './groupRights';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

const NO_GROUPS: PayGroup[] = [];
const NO_RUNS: PayrollRun[] = [];

/** `/payroll/runs`: the pay groups in one month, over its days or as a list; the runs of one group have their own page. */
export function PayrollRunsPage() {
  const { t } = usePayrollTranslation();
  const search = useLocationSearch();
  const query = readRunsQuery(search);
  // Links made before the groups had pages of their own.
  const toGroup = query.newMonth === null ? query.group : null;
  useEffect(() => {
    if (toGroup) navigate(PAYROLL_PATHS.groupRuns(toGroup), { replace: true });
  }, [toGroup]);
  return <RolesGate needsRole>{toGroup ? <LoadingState label={t('landing.title')} /> : <Landing query={query} only={readGroupState(search)} />}</RolesGate>;
}

function Landing({ query: { entity, group, month: wanted, newMonth, view }, only }: { query: ReturnType<typeof readRunsQuery>; /** Only the groups in this state. */ only: GroupState | null }) {
  const { t } = usePayrollTranslation();
  const { t: later } = usePayrunTranslation();
  const { can } = usePermissions();
  const { may } = useGroupRights();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const deleted = useDeletedRun();
  const entities = useLegalEntities();
  const { state, reload } = useLandingData();
  const data = state.status === 'ready' ? state.data : null;
  const [typed, setTyped] = useState('');
  const month = wanted ?? newMonth ?? monthOf(today);
  const groups = (data?.groups ?? NO_GROUPS).filter((item) => (!entity || item.legal_entity_id === entity) && may('VIEW', item.id));
  const people = useGroupPeople(month);
  const unread = (item: PayGroup) => unrunUnread(item, groups, people.unrun);
  const nameOf = useRowName(entities, data?.groups ?? NO_GROUPS);
  const tasks = useGroupTasks({
    data,
    entities,
    first: newMonth ? { what: 'startAny', entity, group, month: newMonth } : null,
    // The link asked for the dialog once; a reload must not open it again.
    onFirstDone: () => navigate(group ? PAYROLL_PATHS.groupRuns(group) : PAYROLL_PATHS.monthRuns({ entity, month: newMonth, view }), { replace: true }),
    onChanged: () => {
      reload();
      people.reload();
    },
    retryMonths: people.reload,
  });

  const rows = data ? rowsOf(groups, data.runs, month, people.unrun, (item) => !people.loading && unread(item)) : [];
  // Only the timeline shows them; a group that is off, or has run a later month, starts no run of this one.
  const coming = useComingWindows(view === 'time' ? rows.filter(({ run, later, group: item }) => !run && !later && item.active).map(({ group: item }) => item.id) : [], month, data);
  const found = useEmployeeMatches(typed, month);
  const words = normalize(typed);
  const rowName = (row: GroupRow) => nameOf(row.group);
  const named = words
    ? rows.filter(({ group: item }) => {
        const { name, beside } = nameOf(item);
        if (found.matches.some((one) => one.month?.pay_group_id === item.id)) return true;
        return normalize(`${name} ${beside ?? ''} ${item.name_ar} ${item.name_en ?? ''}`).includes(words);
      })
    : rows;
  const unsure = (row: GroupRow) => mayBeLate(row, month, unread(row.group));
  // Asked for the late ones, a group nobody can tell about yet is not "none": it is waited for, or shown as not known.
  const shown = only ? named.filter((row) => hasState(row, month, only) || (only === 'late' && unsure(row))) : named;
  const someUnsure = only === 'late' && shown.some(unsure);
  const unknownDays = shown.filter(({ group: item }) => coming.failed.includes(item.id));
  const reading = state.status === 'loading' || entities.load.state.status === 'loading' || (someUnsure && people.loading) || (named.length === 0 && found.loading);
  const employees = employeesIn(shown, people.people);
  /** The month overview is not here, and some group has no other number. */
  const uncounted = people.people === null && employees.missing.length > 0;
  const notes = uncounted
    ? []
    : [
        ...(employees.missing.length > 0 ? [t('landing.count.missing', { names: employees.missing.map(({ group: item }) => nameOf(item).name).join(t('landing.health.join')) })] : []),
        ...(employees.skipped > 0 ? [t('landing.count.skipped')] : []),
        ...(employees.old > 0 ? [t('landing.count.old', { n: employees.old })] : []),
      ];
  const show = (next: Parameters<typeof PAYROLL_PATHS.monthRuns>[0]) => navigate(PAYROLL_PATHS.monthRuns({ entity, month, view, state: only, ...next }), { replace: true });

  return (
    <>
      <PageHeader
        title={t('landing.title')}
        actions={
          can(PERMISSION.payrollRunManage) && entities.load.state.status !== 'failed' ? (
            <Button asChild variant="outline" className="max-md:h-11">
              <Link href={PAYROLL_PATHS.newGroup}>{t('landing.newGroup')}</Link>
            </Button>
          ) : null
        }
      />
      <Notice text={deleted ? t('drop.done', { month: monthLabel(deleted.month), entity: entities.name(deleted.legal_entity_id) }) : null} />
      <EntitiesFailure entities={entities} />
      {tasks.lostGroup ? <InlineMessage tone="warning" role="alert" className="mb-3.5">{t('landing.lostGroup')}</InlineMessage> : null}
      {can(PERMISSION.payrollRunRead) && month <= monthOf(today) ? (
        <MonthCard key={`${entity ?? ''}/${month}`} stored={storedHealth(rows, people.health, people.people, month)} nameOf={(item) => nameOf(item).name} month={month} groups={data?.groups ?? null} entities={entities.list.filter(({ id }) => !entity || id === entity).map(({ id }) => ({ id, name: entities.name(id) }))} />
      ) : null}
      {/* Money of earlier months, whatever month is shown and also while the card is folded. */}
      {can(PERMISSION.payrollRunRead) ? (
        <div className="mb-3.5 flex flex-wrap gap-x-6 gap-y-1.5 empty:hidden max-md:flex-col">
          <UnderpaidSickLine />
          <LateLeaveLine />
          <WaitingMoneyLines />
        </div>
      ) : null}
      <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <MonthSwitch month={month} today={today} runs={data?.runs ?? NO_RUNS} onChange={(next) => show({ month: next })} />
          {rows.length > 1 || typed ? (
            <span className="relative">
              <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4 text-muted-foreground" aria-hidden="true" />
              <Input type="search" aria-label={t(found.may ? 'landing.searchBoth' : 'landing.search')} placeholder={t(found.may ? 'landing.searchBoth' : 'landing.search')} className="h-8.5 w-56 ps-9 max-md:h-11" value={typed} onChange={(event) => setTyped(event.target.value)} />
            </span>
          ) : null}
          {data && rows.length > 0 ? (
            <p className="text-control text-muted-foreground" aria-live="polite">
              {t('landing.employees')}: <span className="font-semibold text-foreground tabular-nums">{reading || uncounted ? '—' : (employees.count ?? '—')}</span>
            </p>
          ) : null}
          {entities.list.length > 1 || entity || rows.length > 1 || only ? (
            <GroupFilter entity={entity} entities={entities} state={only} states={GROUP_STATES.filter((item) => rows.some((row) => hasState(row, month, item) || (item === 'late' && unsure(row))))} onChange={show} />
          ) : null}
        </div>
        <FormSwitch
          label={t('landing.view.label')}
          value={view}
          options={[
            { value: 'time', label: t('landing.view.time') },
            { value: 'list', label: t('landing.view.list') },
          ]}
          onChange={(next) => show({ view: next })}
        />
      </div>
      <EmployeeMatches found={found} month={month} />
      {data && !reading && notes.length > 0 ? <p className="mb-3.5 text-xs text-muted-foreground">{notes.join(' ')}</p> : null}
      {someUnsure && !reading ? (
        <InlineMessage tone="warning" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
          <p className="min-w-0 flex-1 basis-60">{t('landing.lateUnknown')}</p>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={people.reload}>
            {t('landing.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {/* One failed read is said once. */}
      {data && uncounted && people.failed && !someUnsure ? (
        <InlineMessage tone="warning" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
          <p className="min-w-0 flex-1 basis-60">{t('landing.employeesFailed')}</p>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={people.reload}>
            {t('landing.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {data && !reading && unknownDays.length > 0 ? (
        <InlineMessage tone="warning" role="alert" className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
          <p className="min-w-0 flex-1 basis-60">{later('timeline.windows.failed', { names: unknownDays.map((row) => rowName(row).name).join(t('landing.health.join')) })}</p>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={coming.reload}>
            {later('timeline.windows.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      <h2 className="sr-only">{t('landing.groups', { month: monthLabel(month) })}</h2>
      {state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : reading || !data ? (
        <LoadingState lines={6} />
      ) : groups.length === 0 && !entity ? (
        <EmptyState icon={BanknoteIcon} title={t('groups.emptyTitle')} description={t('groups.empty')} />
      ) : only && named.length > 0 && shown.length === 0 ? (
        <div role="status">
          <EmptyState
            icon={BanknoteIcon}
            title={t('landing.empty.stateTitle')}
            description={t('landing.empty.state')}
            action={
              <Button type="button" variant="outline" className="max-md:h-11" onClick={() => show({ state: null })}>
                {t('landing.filter.clear')}
              </Button>
            }
          />
        </div>
      ) : shown.length === 0 ? (
        <div role="status">
          <EmptyState icon={BanknoteIcon} title={t(typed ? (found.may ? 'landing.empty.searchBothTitle' : 'landing.empty.searchTitle') : 'landing.empty.title')} description={t(typed ? 'landing.empty.search' : 'landing.empty.text')} />
        </div>
      ) : view === 'list' ? (
        <GroupList rows={shown} month={month} today={today} nameOf={rowName} people={people.people} payDates={people.payDates} withoutSheet={people.withoutSheet} stepPeople={people.stepPeople} tasks={tasks} />
      ) : (
        <Timeline rows={shown} month={month} today={today} nameOf={rowName} entityName={entities.name} stepPeople={people.stepPeople} steps={people.steps} people={people.people} payDates={people.payDates} coming={coming.windows} withoutSheet={people.withoutSheet} tasks={tasks} />
      )}
      {tasks.dialogs}
    </>
  );
}
