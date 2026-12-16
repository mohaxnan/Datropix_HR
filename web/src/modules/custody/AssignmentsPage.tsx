import { addDays } from '@datropix/date-utils';
import { PackageIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FilterTabs, LoadMore } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useLegalEntities } from '@/modules/payroll/payrollUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useAssignmentSteps } from './assignmentSteps';
import { custodyApi } from './custodyApi';
import type { CustodyStage, CustodySummary } from './custodyTypes';
import { AssignmentsTable, CustodyTabs, useTypeName } from './custodyUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type View = 'open' | 'awaiting' | 'disputed' | 'due' | 'overdue';
const VIEWS: ReadonlyArray<{ key: View; stage?: CustodyStage; count?: keyof CustodySummary }> = [
  { key: 'open', count: 'open' },
  { key: 'awaiting', stage: 'AWAITING_RECEIPT', count: 'awaiting_receipt' },
  { key: 'disputed', stage: 'DISPUTED', count: 'disputed' },
  { key: 'due', stage: 'RETURN_DUE' },
  { key: 'overdue', count: 'overdue' },
];

/** `/custody/assignments`: everything that is with employees now, what waits, and when it is expected back. */
export function AssignmentsPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const typeName = useTypeName();
  const entities = useLegalEntities();
  const directory = useEmployeeDirectory();
  const [view, setView] = useState<View>('open');
  const [typeId, setTypeId] = useState('');
  const [entityId, setEntityId] = useState('');
  const [before, setBefore] = useState('');
  const types = useApiLoad(() => custodyApi.types(client), [client]);
  const stage = VIEWS.find((candidate) => candidate.key === view)!.stage;
  // Overdue = expected back before today; the day the person chose narrows it further, never widens it.
  const yesterday = addDays(today, -1);
  const expectedBefore = view !== 'overdue' ? before : before && before < yesterday ? before : yesterday;
  const list = usePaged(
    (cursor) =>
      custodyApi.listAssignments(client, { status: 'OPEN', stage, type_id: typeId, legal_entity_id: entityId, expected_before: expectedBefore, cursor }),
    [client, stage, typeId, entityId, expectedBefore],
  );
  const summary = useApiLoad(() => custodyApi.summary(client), [client]);
  const steps = useAssignmentSteps(() => {
    list.reload();
    summary.reload();
  });
  const filtered = typeId !== '' || entityId !== '' || before !== '';
  // The server counts the whole company: beside a filter the numbers would not fit the list.
  const counts = summary.state.status === 'ready' && !filtered ? summary.state.data : null;
  return (
    <>
      <PageHeader title={t('open.title')} subtitle={t('open.subtitle')} />
      <CustodyTabs current={CUSTODY_PATHS.assignments} />
      {steps.notice}
      <FilterTabs
        label={t('open.filter')}
        tabs={VIEWS.map(({ key, count }) => ({ key, label: count && counts ? `${t(`open.view.${key}`)} (${counts[count]})` : t(`open.view.${key}`) }))}
        value={view}
        onChange={setView}
      />
      <div className="mb-4 grid gap-3 sm:grid-cols-3 lg:max-w-4xl">
        {types.state.status === 'ready' ? (
          <Field label={t('type.label')}>
            {(control) => (
              <Select {...control} name="type_id" value={typeId} onChange={(event) => setTypeId(event.target.value)}>
                <option value="">{t('type.all')}</option>
                {types.state.status === 'ready'
                  ? types.state.data.items.map((type) => (
                      <option key={type.id} value={type.id}>
                        {typeName(type)}
                      </option>
                    ))
                  : null}
              </Select>
            )}
          </Field>
        ) : null}
        {entities.list.length > 1 ? (
          <Field label={t('open.entity')}>
            {(control) => (
              <Select {...control} name="legal_entity_id" value={entityId} onChange={(event) => setEntityId(event.target.value)}>
                <option value="">{t('open.allEntities')}</option>
                {entities.list.map((entity) => (
                  <option key={entity.id} value={entity.id}>
                    {entities.name(entity.id)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        <Field label={t('open.before')}>
          {(control) => <Input {...control} type="date" name="expected_before" value={before} onChange={(event) => setBefore(event.target.value)} />}
        </Field>
      </div>
      {filtered ? (
        <Button
          type="button"
          variant="link"
          className="mb-4 h-auto px-0"
          onClick={() => {
            setTypeId('');
            setEntityId('');
            setBefore('');
          }}
        >
          {t('open.clear')}
        </Button>
      ) : null}
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageIcon} title={t(filtered ? 'open.emptyFiltered' : `open.empty.${view}`)} description={t(filtered ? 'open.emptyFilteredHint' : 'open.emptyHint')} />
      ) : (
        <>
          <AssignmentsTable
            assignments={list.items}
            caption={t('open.caption')}
            holder={(assignment) => directory.name(assignment.employee_id) || t('common.unknownEmployee')}
            actions={steps.actions}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {steps.dialogs}
    </>
  );
}
