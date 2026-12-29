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
import { GroupList } from './landing/GroupList';
import { useLandingData, useUnrunMonths } from './landing/landingData';
import { type GroupRow, rowsOf } from './landing/landingModel';
import { EntitiesFailure, EntityFilter, FormSwitch, MonthSwitch, useRowName } from './landing/parts';
import { Timeline } from './landing/Timeline';
import { useGroupTasks } from './landing/useGroupTasks';
import { MonthCard } from './MonthCard';
import type { PayGroup } from './payGroups/payGroupsModel';
import { PAYROLL_PATHS, readRunsQuery } from './paths';
import type { PayrollRun } from './payrollTypes';
import { useLegalEntities } from './payrollUi';
import { UnderpaidSickLine } from './UnderpaidSickLeave';
import { usePayrollTranslation } from './usePayrollTranslation';
import { WaitingMoneyLines } from './waiting/OpenSalaries';

const NO_GROUPS: PayGroup[] = [];
const NO_RUNS: PayrollRun[] = [];

/** `/payroll/runs`: the pay groups in one month, over its days or as a list; the runs of one group have their own page. */
export function PayrollRunsPage() {
  const { t } = usePayrollTranslation();
  const query = readRunsQuery(useLocationSearch());
  // Links made before the groups had pages of their own.
  const toGroup = query.newMonth === null ? query.group : null;
  useEffect(() => {
    if (toGroup) navigate(PAYROLL_PATHS.groupRuns(toGroup), { replace: true });
  }, [toGroup]);
  if (toGroup) return <LoadingState label={t('landing.title')} />;
  return <Landing query={query} />;
}

function Landing({ query: { entity, group, month: wanted, newMonth, view } }: { query: ReturnType<typeof readRunsQuery> }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const deleted = useDeletedRun();
  const entities = useLegalEntities();
  const { state, reload } = useLandingData();
  const data = state.status === 'ready' ? state.data : null;
  const [typed, setTyped] = useState('');
  const month = wanted ?? newMonth ?? monthOf(today);
  const groups = (data?.groups ?? NO_GROUPS).filter((item) => !entity || item.legal_entity_id === entity);
  const unrun = useUnrunMonths(groups, month);
  const nameOf = useRowName(entities, data?.groups ?? NO_GROUPS);
  const tasks = useGroupTasks({
    data,
    entities,
    first: newMonth ? { what: 'startAny', entity, group, month: newMonth } : null,
    // The link asked for the dialog once; a reload must not open it again.
    onFirstDone: () => navigate(group ? PAYROLL_PATHS.groupRuns(group) : PAYROLL_PATHS.monthRuns({ entity, month: newMonth, view }), { replace: true }),
    onChanged: reload,
    retryMonths: unrun.reload,
  });

  const rows = data ? rowsOf(groups, data.runs, month, unrun.months, unrun.failed) : [];
  const words = normalize(typed);
  const rowName = (row: GroupRow) => nameOf(row.group);
  const shown = words
    ? rows.filter(({ group: item }) => {
        const { name, beside } = nameOf(item);
        return normalize(`${name} ${beside ?? ''} ${item.name_ar} ${item.name_en ?? ''}`).includes(words);
      })
    : rows;
  const show = (next: Parameters<typeof PAYROLL_PATHS.monthRuns>[0]) => navigate(PAYROLL_PATHS.monthRuns({ entity, month, view, ...next }), { replace: true });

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
        <MonthCard key={`${entity ?? ''}/${month}`} month={month} groups={data?.groups ?? null} entities={entities.list.filter(({ id }) => !entity || id === entity).map(({ id }) => ({ id, name: entities.name(id) }))} />
      ) : null}
      {/* Money of earlier months, whatever month is shown and also while the card is folded. */}
      {can(PERMISSION.payrollRunRead) ? (
        <div className="mb-3.5 flex flex-wrap gap-x-6 gap-y-1.5 empty:hidden max-md:flex-col">
          <UnderpaidSickLine />
          <WaitingMoneyLines />
        </div>
      ) : null}
      <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <MonthSwitch month={month} today={today} runs={data?.runs ?? NO_RUNS} onChange={(next) => show({ month: next })} />
          {entities.list.length > 1 || entity ? (
            <EntityFilter entity={entity} entities={entities} onChange={(next) => show({ entity: next })} />
          ) : null}
          {rows.length > 1 || typed ? (
            <span className="relative">
              <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4 text-muted-foreground" aria-hidden="true" />
              <Input type="search" aria-label={t('landing.search')} placeholder={t('landing.search')} className="h-8.5 w-56 ps-9 max-md:h-11" value={typed} onChange={(event) => setTyped(event.target.value)} />
            </span>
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
      <h2 className="sr-only">{t('landing.groups', { month: monthLabel(month) })}</h2>
      {state.status === 'loading' || entities.load.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.groups.length === 0 ? (
        <EmptyState icon={BanknoteIcon} title={t('groups.emptyTitle')} description={t('groups.empty')} />
      ) : shown.length === 0 ? (
        <div role="status">
          <EmptyState icon={BanknoteIcon} title={t(typed ? 'landing.empty.searchTitle' : 'landing.empty.title')} description={t(typed ? 'landing.empty.search' : 'landing.empty.text')} />
        </div>
      ) : view === 'list' ? (
        <GroupList rows={shown} month={month} today={today} nameOf={rowName} tasks={tasks} />
      ) : (
        <Timeline rows={shown} month={month} today={today} nameOf={rowName} entityName={entities.name} tasks={tasks} />
      )}
      {tasks.dialogs}
    </>
  );
}
