import { BuildingIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { monthOf } from '@/modules/leave/leaveModel';
import { MonthCheckList } from './MonthCheckList';
import { MonthSteps } from './MonthSteps';
import { WAITING } from './monthModel';
import { unrunGroupsOf } from './payGroups/payGroupsModel';
import { UnrunGroupMonths } from './payGroups/UnrunGroupMonths';
import { PAYROLL_PATHS, isMonth, readMonthQuery } from './paths';
import { payrollApi } from './payrollApi';
import { useLegalEntities } from './payrollUi';
import { useMonthCheck } from './useMonthCheck';
import { usePayrollTranslation } from './usePayrollTranslation';
import '@/modules/payroll/words/work';

/** `/payroll/month` — what stops or changes a salary this month, and the next step of the month (T-0202). */
export function MonthPage() {
  const permissions = usePermissions();
  // Not "you may not": somebody without the right learns nothing of this page.
  return permissions.can(PERMISSION.payrollRunRead) ? <MonthOfEntity /> : <NotFoundPage />;
}

function MonthOfEntity() {
  const { t } = usePayrollTranslation();
  const thisMonth = monthOf(useTodayCivilDate());
  const query = readMonthQuery(useLocationSearch());
  const entities = useLegalEntities();
  // An address written by hand: a coming month has nothing to check.
  const month = query.month && query.month <= thisMonth ? query.month : thisMonth;
  const entity = query.entity ?? entities.list[0]?.id ?? null;
  const load = entities.load.state;
  const go = (nextEntity: string | null, nextMonth: string) => navigate(PAYROLL_PATHS.month(nextEntity, nextMonth), { replace: true });
  return (
    <>
      <PageHeader title={t('payMonth.title')} subtitle={t('payMonth.subtitle')} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
      </p>
      {load.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : load.status === 'failed' ? (
        <ApiFailureState failure={load.failure} onRetry={entities.load.reload} />
      ) : !entity ? (
        <EmptyState icon={BuildingIcon} title={t('payMonth.noEntityTitle')} description={t('payMonth.noEntity')} />
      ) : (
        <>
          <div className="mb-6 grid gap-4 sm:grid-cols-2 lg:max-w-2xl">
            {entities.list.length > 1 ? (
              <Field label={t('runs.entity')}>
                {(control) => (
                  <Select {...control} name="entity" value={entity} onChange={({ target }) => go(target.value, month)}>
                    {entities.list.map(({ id }) => <option key={id} value={id}>{entities.name(id)}</option>)}
                  </Select>
                )}
              </Field>
            ) : null}
            <Field label={t('runs.month')}>
              {(control) => (
                <Input
                  {...control}
                  type="month"
                  name="month"
                  value={month}
                  max={thisMonth}
                  onChange={({ target }) => (isMonth(target.value) && target.value <= thisMonth ? go(entity, target.value) : undefined)}
                />
              )}
            </Field>
          </div>
          <MonthView key={`${entity}/${month}`} entity={entity} month={month} />
        </>
      )}
    </>
  );
}

function MonthView({ entity, month }: { entity: string; month: string }) {
  const client = useApiClient();
  const readState = () => payrollApi.monthState(client, { legal_entity_id: entity, month });
  const { state, reload, setData } = useApiLoad(readState, [client, entity, month]);
  const check = useMonthCheck(entity, month, true);
  const [wanted, setWanted] = useState('');
  const heading = useRef<HTMLHeadingElement>(null);

  /** The steps are read again with the list; they stay on screen meanwhile. */
  async function again() {
    const [fresh] = await Promise.all([callApi(readState), check.check()]);
    if (fresh.ok) setData(fresh.data);
  }

  // Said once, from the newer of the two answers: the steps when they are read, else the last check.
  const unrun = unrunGroupsOf(state.status === 'ready' ? state.data : check.last?.data);

  // One refusal is enough for the whole page.
  if (state.status === 'failed' && state.failure.kind !== 'error') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  return (
    <>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <MonthSteps
          state={state.data}
          onShowWaiting={() => {
            setWanted(WAITING);
            heading.current?.scrollIntoView({ block: 'start' });
            heading.current?.focus({ preventScroll: true });
          }}
        />
      )}
      <UnrunGroupMonths entity={entity} groups={unrun} />
      <MonthCheckList {...check} onCheck={() => void again()} wanted={wanted} onWanted={setWanted} headingRef={heading} />
    </>
  );
}
