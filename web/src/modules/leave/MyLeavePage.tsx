import { CalendarDaysIcon, PlusIcon, UserRoundXIcon } from 'lucide-react';
import { Fragment, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Notice, NotSet, TableRegion } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { HalfDayLine } from './HalfDayUi';
import { requestX100 } from './halfDayModel';
import { formatDaysX100, myOfferedTypes } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { LeaveChangeKind, LeaveRequest, LeaveStatus, RequestableLeaveType } from './leaveTypes';
import { LeaveChangeButtons, LeaveChangeState, MyLeaveChanges, useLeaveChange } from './LeaveChanges';
import { BalanceCards, CancellationNote, LeaveStatusBadge, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { LeavePaperCell } from './LeavePapers';
import { RequestLeaveDialog } from './RequestLeaveDialog';
import { useLeaveTranslation } from './useLeaveTranslation';

type Tab = 'all' | 'PENDING' | 'APPROVED' | 'closed';

export function matchesTab(status: LeaveStatus, tab: Tab): boolean {
  if (tab === 'all') return true;
  if (tab === 'closed') return status === 'REJECTED' || status === 'CANCELLED';
  return status === tab;
}

/** `/leave` — my balances per type, "Request leave", my requests with their approval status. */
export function MyLeavePage() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const me = useApiLoad(() => leaveApi.me(client), [client]);

  return (
    <>
      <PageHeader title={t('my.title')} subtitle={t('my.subtitle')} />
      {me.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : me.state.status === 'failed' ? (
        <ApiFailureState failure={me.state.failure} onRetry={me.reload} />
      ) : me.state.data.employee_id ? (
        <MyLeaveBody employeeId={me.state.data.employee_id} requestable={me.state.data.requestable_types} />
      ) : (
        <EmptyState icon={UserRoundXIcon} title={t('my.notLinkedTitle')} description={t('my.notLinked')} />
      )}
    </>
  );
}

function MyLeaveBody({ employeeId, requestable }: { employeeId: string; requestable: readonly RequestableLeaveType[] | undefined }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const leaveTypes = useLeaveTypes();
  const balances = useApiLoad(() => leaveApi.balances(client, employeeId), [client, employeeId]);
  const list = usePaged((cursor) => leaveApi.listRequests(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [tab, setTab] = useState<Tab>('all');
  const [requesting, setRequesting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const balanceItems = balances.state.status === 'ready' ? balances.state.data.items : [];
  // T-0248 S4: only what the server says I may ask for myself (audience, HR-only and gender applied there).
  const offered = myOfferedTypes(requestable, leaveTypes.list);
  const maySubmit = permissions.can(PERMISSION.leaveSubmit);
  const canRequest = maySubmit && offered.length > 0;
  // u645-11: the server sent no type to ask for: say so where the button would be. An answer without the list
  // (`undefined`) is not "none".
  const noTypes = maySubmit && requestable !== undefined && requestable.length === 0;

  function submitted(request: LeaveRequest) {
    setRequesting(false);
    setNotice(t('request.submitted'));
    list.update((items) => [request, ...items]);
    balances.reload();
    setTab('all');
  }

  // T-0153: a change waits for approval; an extension reserves its days at once, so the balances are read again too.
  const [changesSent, setChangesSent] = useState(0);
  const change = useLeaveChange({
    typeName: leaveTypes.name,
    onSent: (message) => {
      setNotice(message);
      setChangesSent((n) => n + 1);
      list.reload();
      balances.reload();
    },
    onStale: list.reload,
  });

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold">{t('my.balances')}</h2>
        {canRequest ? (
          <Button type="button" onClick={() => setRequesting(true)}>
            <PlusIcon aria-hidden="true" />
            {t('my.request')}
          </Button>
        ) : noTypes ? (
          <p className="text-sm text-muted-foreground">{t('my.noTypes')}</p>
        ) : null}
      </div>
      <Notice text={notice} />
      {balances.state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : balances.state.status === 'failed' ? (
        <ApiFailureState failure={balances.state.failure} onRetry={balances.reload} />
      ) : balanceItems.length === 0 ? (
        <EmptyState icon={CalendarDaysIcon} title={t('my.noBalancesTitle')} description={t('my.noBalances')} />
      ) : (
        <BalanceCards items={balanceItems} typeName={leaveTypes.name} />
      )}

      <h2 className="mb-4 mt-8 text-base font-semibold">{t('my.requests')}</h2>
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : (
        <>
          <FilterTabs
            label={t('my.requests')}
            value={tab}
            onChange={setTab}
            tabs={[
              { key: 'all', label: t('tab.all') },
              { key: 'PENDING', label: t('status.PENDING') },
              { key: 'APPROVED', label: t('status.APPROVED') },
              { key: 'closed', label: t('tab.closed') },
            ]}
          />
          <LeaveRequestTable
            requests={list.items.filter((request) => matchesTab(request.status, tab))}
            typeName={leaveTypes.name}
            caption={t('my.requests')}
            me={employeeId}
            emptyText={tab === 'all' ? t('my.noRequests') : t('my.noRequestsTab')}
            onChanged={(changed) => list.update((items) => items.map((item) => (item.id === changed.id ? changed : item)))}
            onChange={(leave, kind) => change.open({ leave, kind, own: true, employeeId })}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      <MyLeaveChanges employeeId={employeeId} typeName={leaveTypes.name} version={changesSent} />
      {change.dialog}
      {requesting ? (
        <RequestLeaveDialog
          types={offered}
          balances={balanceItems}
          onClose={() => setRequesting(false)}
          onSubmitted={submitted}
        />
      ) : null}
    </>
  );
}

/** Leave requests: type, dates (both calendars), days, status, link to the approval path. */
export function LeaveRequestTable({
  requests,
  typeName,
  caption,
  emptyText,
  employeeName,
  cancel,
  me,
  onChanged,
  onChange,
}: {
  requests: readonly LeaveRequest[];
  typeName: (code: string) => string;
  caption: string;
  emptyText: string;
  /** When set, an employee column is shown (HR lists). */
  employeeName?: (employeeId: string) => string;
  /** HR: taking back an approved leave (T-0221), where it may be offered. */
  cancel?: { offered: (request: LeaveRequest) => boolean; open: (request: LeaveRequest) => void };
  /** The signed-in employee: he may add papers to his own requests (T-0208). */
  me: string | null;
  /** The papers of a request changed (T-0208): its row as it is now. */
  onChanged: (request: LeaveRequest) => void;
  /** Ask for a change of an approved leave (T-0153): offered for what the server says is open. */
  onChange?: (request: LeaveRequest, kind: LeaveChangeKind) => void;
}) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  if (requests.length === 0) {
    return <EmptyState icon={CalendarDaysIcon} title={t('my.noRequestsTitle')} description={emptyText} />;
  }
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {employeeName ? <th scope="col" className={leaveThClasses}>{t('col.employee')}</th> : null}
            <th scope="col" className={leaveThClasses}>{t('col.type')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.from')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.to')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.days')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.status')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.approval')}</th>
          </tr>
        </thead>
        <tbody>
          {requests.map((request) => (
            <Fragment key={request.id}>
              <tr className="border-t border-border">
                {employeeName ? <td data-label={t('col.employee')} className={leaveTdClasses}>{employeeName(request.employee_id)}</td> : null}
                <th scope="row" className={leaveThClasses}>
                  {typeName(request.leave_type_code)}
                  <HalfDayLine request={request} />
                  {request.note ? <span className="block text-xs font-normal text-muted-foreground">{request.note}</span> : null}
                  <div className="mt-1 font-normal empty:hidden">
                    <LeavePaperCell
                      request={request}
                      name={t('paper.of', { type: typeName(request.leave_type_code), from: dates.civil(request.start_date) })}
                      me={me}
                      onChanged={onChanged}
                    />
                  </div>
                </th>
                <td data-label={t('col.from')} className={leaveTdClasses}>{dates.civil(request.start_date)}</td>
                <td data-label={t('col.to')} className={leaveTdClasses}>{dates.civil(request.end_date)}</td>
                <td data-label={t('col.days')} className={`${leaveTdClasses} tabular-nums`}>{formatDaysX100(requestX100(request))}</td>
                <td data-label={t('col.status')} className={leaveTdClasses}>
                  <LeaveStatusBadge status={request.status} />
                  <LeaveChangeState request={request} />
                </td>
                <td data-label={t('col.approval')} className={leaveTdClasses}>
                  {request.approval_request_id ? (
                    <Link
                      href={APPROVALS_PATHS.request(request.approval_request_id)}
                      className="text-primary underline-offset-4 hover:underline"
                      aria-label={t('col.approvalLink', { type: typeName(request.leave_type_code), from: dates.civil(request.start_date) })}
                    >
                      {t('col.approvalView')}
                    </Link>
                  ) : (
                    <NotSet />
                  )}
                  {onChange ? (
                    <LeaveChangeButtons
                      request={request}
                      name={t('paper.of', { type: typeName(request.leave_type_code), from: dates.civil(request.start_date) })}
                      onOpen={(kind) => onChange(request, kind)}
                    />
                  ) : null}
                  {cancel?.offered(request) ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="mt-2 flex"
                      onClick={() => cancel.open(request)}
                      aria-label={t('takeBack.actionRow', { type: typeName(request.leave_type_code), from: dates.civil(request.start_date) })}
                    >
                      {t('takeBack.action')}
                    </Button>
                  ) : null}
                </td>
              </tr>
              {request.cancellation ? (
                <tr>
                  <td colSpan={employeeName ? 7 : 6} className="px-4 pb-3 text-xs text-muted-foreground">
                    <CancellationNote cancellation={request.cancellation} />
                  </td>
                </tr>
              ) : null}
            </Fragment>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}
