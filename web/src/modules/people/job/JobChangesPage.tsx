import { CalendarCheckIcon } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PEOPLE_PAGE_SIZE } from '../peopleApi';
import { PEOPLE_PATHS } from '../paths';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { useMyEmployee } from '@/modules/time/timeUi';
import { ChangeCard } from './ChangeCard';
import { type EmploymentChange, type EmploymentChangeStatus, jobApi } from './jobApi';
import { CancelChangeDialog, managersOf } from './JobTab';
import { useJobNames } from './useJobNames';

/** The two HR acts on come first. */
const STATUSES: readonly EmploymentChangeStatus[] = ['SCHEDULED', 'FAILED', 'APPLIED', 'CANCELLED'];
const NO_CHANGES: EmploymentChange[] = [];

/** `/people/job-changes` — the dated changes of the whole company, earliest date first. */
export function JobChangesPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick } = useBilingual();
  const [status, setStatus] = useState<EmploymentChangeStatus>('SCHEDULED');
  const { state, reload, setData } = useApiLoad(
    () => jobApi.listCompanyChanges(client, { status, limit: PEOPLE_PAGE_SIZE }),
    [client, status],
  );
  const mine = useMyEmployee();
  const me = mine.state.status === 'ready' ? mine.state.data.employee_id : null;
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [cancelling, setCancelling] = useState<EmploymentChange | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const items = state.status === 'ready' ? state.data.items : NO_CHANGES;
  const names = useJobNames(useMemo(() => managersOf(items), [items]));
  const mayWrite = can(PERMISSION.employeeWrite);

  async function loadMore(cursor: string) {
    if (state.status !== 'ready') return;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() => jobApi.listCompanyChanges(client, { status, limit: PEOPLE_PAGE_SIZE, cursor }));
    setLoadingMore(false);
    if (outcome.ok) setData({ items: appendUnique(state.data.items, outcome.data.items), page: outcome.data.page });
    else setMoreFailure(outcome.failure);
  }

  return (
    <>
      <PageHeader title={t('jobChanges.title')} subtitle={t('jobChanges.subtitle')} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      <Field label={t('jobChanges.show')} className="mb-4 max-w-xs">
        {(control) => (
          <Select
            {...control}
            value={status}
            disabled={loadingMore}
            onChange={(event) => {
              setStatus(event.target.value as EmploymentChangeStatus);
              setNotice(null);
              setMoreFailure(null);
            }}
          >
            {STATUSES.map((value) => (
              <option key={value} value={value}>
                {t(`jobChanges.filter.${value}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={CalendarCheckIcon} title={t(`jobChanges.empty.${status}`)} description={t('jobChanges.emptyHelp')} />
      ) : (
        <div className="flex flex-col gap-4">
          <ul aria-label={t('jobChanges.title')} className="flex flex-col gap-3">
            {items.map((change) => (
              <ChangeCard
                key={change.id}
                change={change}
                name={names.name}
                heading={
                  <h2 className="text-base font-semibold">
                    <Link
                      href={PEOPLE_PATHS.employeeJob(change.employee.id)}
                      className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      {pick(change.employee.full_name_ar, change.employee.full_name_en)}
                    </Link>{' '}
                    <span className="text-xs font-normal text-muted-foreground">
                      <Ltr>{change.employee.employee_code}</Ltr>
                    </span>
                  </h2>
                }
                onCancel={mayWrite ? () => setCancelling(change) : undefined}
                papers={{ mayChange: mayWrite && change.employee.id !== me, onClosed: reload }}
              />
            ))}
          </ul>
          {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
          {state.data.page.next_cursor ? (
            <Button
              variant="outline"
              className="self-center"
              disabled={loadingMore}
              onClick={() => void loadMore(state.data.page.next_cursor!)}
            >
              {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
            </Button>
          ) : null}
        </div>
      )}
      {cancelling ? (
        <CancelChangeDialog
          change={cancelling}
          onClose={() => setCancelling(null)}
          onCancelled={() => {
            setCancelling(null);
            setNotice(t('job.cancel.done'));
            reload();
          }}
        />
      ) : null}
    </>
  );
}
