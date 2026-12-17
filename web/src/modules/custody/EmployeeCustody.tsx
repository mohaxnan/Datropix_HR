import { BadgeCheckIcon, PackageIcon, PackageOpenIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { LoadMore } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { AssignDialog } from './MovementDialogs';
import { useAssignmentSteps } from './assignmentSteps';
import { custodyApi } from './custodyApi';
import type { Clearance } from './custodyTypes';
import { AssignmentsTable, Money, PaperButton } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

/**
 * The custody tab of an employee's record (HR): what he holds now (clearance), the history, and every
 * step: hand over, take back, pass on, answer his objection, record the signed form, print the papers.
 */
export function EmployeeCustodyTab({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const list = usePaged((cursor) => custodyApi.listAssignments(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const clearance = useApiLoad(() => custodyApi.clearance(client, employeeId), [client, employeeId]);
  const [assigning, setAssigning] = useState(false);
  const reload = () => {
    list.reload();
    clearance.reload();
  };
  const steps = useAssignmentSteps(reload);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <ClearanceSummary state={clearance.state} />
        {clearance.state.status === 'ready' && clearance.state.data.cleared ? <PaperButton paper={{ kind: 'CLEARANCE', employeeId }} /> : null}
        {steps.mayManage && steps.isMe(employeeId) === false ? (
          <Button type="button" className="ms-auto max-sm:h-11 max-sm:w-full" onClick={() => setAssigning(true)}>
            <UserPlusIcon aria-hidden="true" />
            {t('tab.assign')}
          </Button>
        ) : null}
      </div>
      {steps.notice}
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageIcon} title={t('tab.emptyTitle')} description={t('tab.empty')} />
      ) : (
        <>
          <AssignmentsTable assignments={list.items} caption={t('tab.caption')} actions={steps.actions} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {assigning ? (
        <AssignDialog
          employeeId={employeeId}
          onClose={(stale) => {
            setAssigning(false);
            if (stale) reload();
          }}
          onSaved={(assignment) => {
            setAssigning(false);
            steps.say(t('done.assignedShort', { name: assignment.asset_name }));
            reload();
          }}
        />
      ) : null}
      {steps.dialogs}
    </div>
  );
}

function ClearanceSummary({ state }: { state: LoadState<Clearance> }) {
  const { t } = useCustodyTranslation();
  if (state.status !== 'ready') return null;
  const { outstanding, outstanding_value: value } = state.data;
  return outstanding.length === 0 ? (
    <p className="flex items-center gap-2 text-sm text-muted-foreground">
      <BadgeCheckIcon className="size-4" aria-hidden="true" />
      {t('clearance.cleared')}
    </p>
  ) : (
    <p className="flex flex-wrap items-center gap-2 text-sm">
      <PackageOpenIcon className="size-4" aria-hidden="true" />
      {t('clearance.holding', { count: outstanding.length })}
      {value > 0 ? (
        <span className="text-muted-foreground">
          ({t('clearance.bookValue')} <Money halalas={value} unit />)
        </span>
      ) : null}
    </p>
  );
}

/**
 * For the end-of-service settlement: the custody the employee has not returned yet (clearance).
 * Nothing is shown while loading or when the viewer may not see custody (403) — the settlement
 * stays usable; a failure says the check could not be made.
 */
export function CustodyClearanceNotice({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const clearance = useApiLoad(() => custodyApi.clearance(client, employeeId), [client, employeeId]);
  const state = clearance.state;
  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    return state.failure.kind === 'denied' ? null : (
      <InlineMessage tone="info" className="print:hidden">
        {t('clearance.failed')}{' '}
        <button type="button" className="underline underline-offset-4" onClick={clearance.reload}>
          {t('clearance.retry')}
        </button>
      </InlineMessage>
    );
  }
  const { outstanding, outstanding_value: value } = state.data;
  if (outstanding.length === 0) {
    return (
      <InlineMessage tone="success" className="print:hidden">
        {t('clearance.eosCleared')}
      </InlineMessage>
    );
  }
  return (
    <InlineMessage tone="warning" role="status" className="print:hidden">
      <span className="font-semibold">{t('clearance.eosWarning', { count: outstanding.length })}</span>
      {value > 0 ? (
        <>
          {' '}
          {t('clearance.bookValue')} <Money halalas={value} unit />
        </>
      ) : null}
      <ul className="mt-1 list-disc ps-5">
        {outstanding.map((item) => (
          <li key={item.id}>
            {item.asset_name} ({t(`category.${item.category}`)} · <bdi dir="ltr">{item.asset_code}</bdi>)
          </li>
        ))}
      </ul>
      <Link href={PEOPLE_PATHS.employee(employeeId)} className="underline underline-offset-4">
        {t('clearance.openRecord')}
      </Link>
    </InlineMessage>
  );
}
