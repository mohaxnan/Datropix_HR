import { ArrowLeftRightIcon, BadgeCheckIcon, CircleMinusIcon, FileSignatureIcon, PackageIcon, PackageOpenIcon, PencilIcon, UndoIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Notice } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { AssignDialog, CancelHandoverDialog, CorrectDialog, ReturnDialog, TransferDialog } from './MovementDialogs';
import { custodyApi } from './custodyApi';
import { isOpenStage, refusalOf, returnedText, stageOf } from './custodyModel';
import type { Assignment, Clearance } from './custodyTypes';
import { AssignmentPapers, AssignmentsTable, Money, PaperButton, RowButton } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

type TabDialog = { kind: 'assign' } | { kind: 'return' | 'transfer' | 'correct' | 'cancel'; assignment: Assignment };

/**
 * The custody tab of an employee's record (HR): what he holds now (clearance), the history, and every
 * step: hand over, take back, pass on, answer his objection, record the signed form, print the papers.
 */
export function EmployeeCustodyTab({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const directory = useEmployeeDirectory();
  const me = useMyEmployee();
  const list = usePaged((cursor) => custodyApi.listAssignments(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const clearance = useApiLoad(() => custodyApi.clearance(client, employeeId), [client, employeeId]);
  const [dialog, setDialog] = useState<TabDialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [signing, setSigning] = useState<string | null>(null);
  const [signFailure, setSignFailure] = useState<ApiFailure | null>(null);
  const mayManage = can(PERMISSION.custodyAssignmentManage);
  /** Nobody closes or changes his own custody (the server refuses OWN_CUSTODY). */
  const own = me.state.status === 'ready' && me.state.data.employee_id === employeeId;

  const reload = () => {
    list.reload();
    clearance.reload();
  };
  const done = (text: string) => {
    setDialog(null);
    setNotice(text);
    reload();
  };
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) reload();
  };
  async function recordSignedForm(assignment: Assignment) {
    setSigning(assignment.id);
    setSignFailure(null);
    const outcome = await callApi(() => custodyApi.acknowledge(client, assignment.id));
    setSigning(null);
    if (!outcome.ok) {
      setSignFailure(outcome.failure);
      return;
    }
    list.update((items) => items.map((item) => (item.id === assignment.id ? outcome.data : item)));
    setNotice(t('done.signedForm', { name: assignment.asset_name }));
  }

  const actions = (assignment: Assignment) => {
    const stage = stageOf(assignment);
    const open = isOpenStage(stage);
    const act = (kind: 'return' | 'transfer' | 'correct' | 'cancel') => () => setDialog({ kind, assignment });
    return (
      <>
        {mayManage && open && own ? <p className="max-w-60 text-xs text-muted-foreground">{t('own.note')}</p> : null}
        {mayManage && !own && stage === 'DISPUTED' ? (
          <>
            <RowButton icon={PencilIcon} label={t('correct.open')} onClick={act('correct')} />
            <RowButton icon={CircleMinusIcon} label={t('cancelHandover.open')} onClick={act('cancel')} />
          </>
        ) : null}
        {mayManage && !own && open && stage !== 'DISPUTED' ? (
          <>
            <RowButton icon={UndoIcon} label={t('assets.return')} onClick={act('return')} />
            <RowButton icon={ArrowLeftRightIcon} label={t('assets.transfer')} onClick={act('transfer')} />
          </>
        ) : null}
        {mayManage && !own && stage === 'AWAITING_RECEIPT' ? (
          <RowButton icon={FileSignatureIcon} label={t('tab.recordSignedForm')} disabled={signing === assignment.id} onClick={() => void recordSignedForm(assignment)} />
        ) : null}
        <AssignmentPapers assignment={assignment} />
      </>
    );
  };

  const signRefused = signFailure ? refusalOf(signFailure.details) : null;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <ClearanceSummary state={clearance.state} />
        {clearance.state.status === 'ready' && clearance.state.data.cleared ? <PaperButton paper={{ kind: 'CLEARANCE', employeeId }} /> : null}
        {mayManage && !own ? (
          <Button type="button" className="ms-auto max-sm:h-11 max-sm:w-full" onClick={() => setDialog({ kind: 'assign' })}>
            <UserPlusIcon aria-hidden="true" />
            {t('tab.assign')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {signRefused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`refused.${signRefused}`)}
        </InlineMessage>
      ) : signFailure ? (
        <SaveFailureMessage failure={signFailure} />
      ) : null}
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageIcon} title={t('tab.emptyTitle')} description={t('tab.empty')} />
      ) : (
        <>
          <AssignmentsTable assignments={list.items} caption={t('tab.caption')} actions={actions} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {dialog?.kind === 'assign' ? (
        <AssignDialog employeeId={employeeId} onClose={close} onSaved={(assignment) => done(t('done.assignedShort', { name: assignment.asset_name }))} />
      ) : null}
      {dialog?.kind === 'return' ? (
        <ReturnDialog assignment={dialog.assignment} onClose={close} onSaved={(assignment) => done(t(returnedText(assignment), { name: assignment.asset_name }))} />
      ) : null}
      {dialog?.kind === 'transfer' ? (
        <TransferDialog
          assignment={dialog.assignment}
          onClose={close}
          onSaved={(opened) => done(t('done.transferred', { name: opened.asset_name, employee: directory.name(opened.employee_id) || t('common.unknownEmployee') }))}
        />
      ) : null}
      {dialog?.kind === 'correct' ? (
        <CorrectDialog assignment={dialog.assignment} onClose={close} onSaved={(assignment) => done(t('done.corrected', { name: assignment.asset_name }))} />
      ) : null}
      {dialog?.kind === 'cancel' ? (
        <CancelHandoverDialog assignment={dialog.assignment} onClose={close} onSaved={(assignment) => done(t('done.handoverCancelled', { name: assignment.asset_name }))} />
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
