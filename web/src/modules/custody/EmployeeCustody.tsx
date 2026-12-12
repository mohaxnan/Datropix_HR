import { BadgeCheckIcon, FileSignatureIcon, PackageIcon, PackageOpenIcon, UndoIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Notice } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useMyEmployee } from '@/modules/time/timeUi';
import { AssignDialog, ReturnDialog } from './CustodyDialogs';
import { custodyApi } from './custodyApi';
import type { Assignment, Clearance } from './custodyTypes';
import { AssignmentsTable, Money, RowButton } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

/** One employee's assignments, newest first, with "show more". */
function useAssignments(employeeId: string) {
  const client = useApiClient();
  return usePaged((cursor) => custodyApi.listAssignments(client, { employee_id: employeeId, cursor }), [client, employeeId]);
}

/** Acknowledge one receipt; the server records EMPLOYEE (oneself) or SIGNED_FORM (HR). */
function useAcknowledge(onDone: (assignment: Assignment) => void) {
  const client = useApiClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function acknowledge(id: string) {
    setBusy(id);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.acknowledge(client, id));
    setBusy(null);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
  }
  return { busy, failure, acknowledge };
}

/**
 * The custody tab of an employee's record (HR): what he holds now (clearance), the history, and
 * assign / return / record the signed acknowledgement form.
 */
export function EmployeeCustodyTab({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const list = useAssignments(employeeId);
  const clearance = useApiLoad(() => custodyApi.clearance(client, employeeId), [client, employeeId]);
  const [dialog, setDialog] = useState<{ kind: 'assign' } | { kind: 'return'; assignment: Assignment } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayManage = can(PERMISSION.custodyAssignmentManage);

  const refresh = (text: string) => {
    setDialog(null);
    setNotice(text);
    list.reload();
    clearance.reload();
  };
  const ack = useAcknowledge((assignment) => {
    list.update((items) => items.map((item) => (item.id === assignment.id ? assignment : item)));
    setNotice(t('done.signedForm', { name: assignment.asset_name }));
  });

  const caption = t('tab.caption');
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <ClearanceSummary state={clearance.state} />
        {mayManage ? (
          <Button type="button" className="ms-auto" onClick={() => setDialog({ kind: 'assign' })}>
            <UserPlusIcon aria-hidden="true" />
            {t('tab.assign')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {ack.failure ? <SaveFailureMessage failure={ack.failure} /> : null}
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageIcon} title={t('tab.emptyTitle')} description={t('tab.empty')} />
      ) : (
        <>
          <AssignmentsTable
            assignments={list.items}
            caption={caption}
            actions={
              mayManage
                ? (assignment) =>
                    assignment.status === 'OPEN' ? (
                      <>
                        <RowButton icon={UndoIcon} label={t('assets.return')} onClick={() => setDialog({ kind: 'return', assignment })} />
                        {assignment.acknowledged ? null : (
                          <RowButton
                            icon={FileSignatureIcon}
                            label={t('tab.recordSignedForm')}
                            disabled={ack.busy === assignment.id}
                            onClick={() => void ack.acknowledge(assignment.id)}
                          />
                        )}
                      </>
                    ) : null
                : undefined
            }
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {dialog?.kind === 'assign' ? (
        <AssignDialog employeeId={employeeId} onClose={() => setDialog(null)} onSaved={(assignment) => refresh(t('done.assignedShort', { name: assignment.asset_name }))} />
      ) : null}
      {dialog?.kind === 'return' ? (
        <ReturnDialog
          assignment={dialog.assignment}
          onClose={() => setDialog(null)}
          onSaved={(assignment) => refresh(t(assignment.condition_in === 'LOST' ? 'done.lost' : 'done.returned', { name: assignment.asset_name }))}
        />
      ) : null}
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

/** `/custody/mine` — what the signed-in employee holds, with "I received it" for unacknowledged items. */
export function MyCustodyPage() {
  const { t } = useCustodyTranslation();
  const me = useMyEmployee();
  if (me.state.status === 'loading') return <LoadingState lines={5} />;
  if (me.state.status === 'failed') return <ApiFailureState failure={me.state.failure} onRetry={me.reload} />;
  const employeeId = me.state.data.employee_id;
  if (!employeeId) {
    return (
      <>
        <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
        <InlineMessage tone="info">{t('mine.notLinked')}</InlineMessage>
      </>
    );
  }
  return <MyCustody employeeId={employeeId} />;
}

function MyCustody({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const list = useAssignments(employeeId);
  const [notice, setNotice] = useState<string | null>(null);
  const ack = useAcknowledge((assignment) => {
    list.update((items) => items.map((item) => (item.id === assignment.id ? assignment : item)));
    setNotice(t('done.acknowledged', { name: assignment.asset_name }));
  });
  const waiting = list.items.filter((item) => item.status === 'OPEN' && !item.acknowledged).length;
  const caption = t('mine.caption');
  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
      <Notice text={notice} />
      {ack.failure ? <SaveFailureMessage failure={ack.failure} /> : null}
      {waiting > 0 ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('mine.waiting', { count: waiting })}
        </InlineMessage>
      ) : null}
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageIcon} title={t('mine.emptyTitle')} description={t('mine.empty')} />
      ) : (
        <>
          <AssignmentsTable
            assignments={list.items}
            caption={caption}
            actions={(assignment) =>
              assignment.status === 'OPEN' && !assignment.acknowledged ? (
                <RowButton
                  icon={BadgeCheckIcon}
                  label={ack.busy === assignment.id ? t('common.saving') : t('mine.acknowledge')}
                  disabled={ack.busy === assignment.id}
                  onClick={() => void ack.acknowledge(assignment.id)}
                />
              ) : null
            }
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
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
