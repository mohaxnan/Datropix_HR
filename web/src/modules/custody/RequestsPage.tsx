import { CircleMinusIcon, InboxIcon, UndoIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { useNarrow } from '@/modules/approvals/designer/designerUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { AssignDialog, ReturnDialog } from './MovementDialogs';
import { WithdrawDialog } from './RequestDialogs';
import { useOpenCase } from './damageUi';
import { custodyApi } from './custodyApi';
import { returnedText } from './custodyModel';
import type { Assignment, CustodyRequest, CustodyRequestKind, CustodyRequestStatus, CustodySummary } from './custodyTypes';
import { CloseReason, CustodyTabs, RequestBadge, RowButton, tdClasses, thClasses, useTypeName } from './custodyUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type View = 'handOver' | 'collect' | 'deciding' | 'all';
const VIEWS: ReadonlyArray<{ key: View; kind?: CustodyRequestKind; status?: CustodyRequestStatus; count?: keyof CustodySummary }> = [
  { key: 'handOver', kind: 'ISSUE', status: 'APPROVED', count: 'requests_to_hand_over' },
  { key: 'collect', kind: 'RETURN', status: 'APPROVED', count: 'requests_to_collect' },
  { key: 'deciding', status: 'PENDING' },
  { key: 'all' },
];

type RequestsDialog = { kind: 'assign' | 'withdraw'; request: CustodyRequest } | { kind: 'return'; assignment: Assignment };

/** `/custody/requests`: what employees asked for, in every status; the waiting ones are done from here. */
export function CustodyRequestsPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const typeName = useTypeName();
  const me = useMyEmployee();
  const [view, setView] = useState<View>('handOver');
  const { kind, status } = VIEWS.find((candidate) => candidate.key === view)!;
  const list = usePaged((cursor) => custodyApi.listRequests(client, { kind, status, cursor }), [client, kind, status]);
  const summary = useApiLoad(() => custodyApi.summary(client), [client]);
  const counts = summary.state.status === 'ready' ? summary.state.data : null;
  const [dialog, setDialog] = useState<RequestsDialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const narrow = useNarrow();
  const mayManage = can(PERMISSION.custodyAssignmentManage);
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const damage = useOpenCase((employeeId) => (me.state.status === 'loading' ? null : employeeId === myId));

  const reload = () => {
    list.reload();
    summary.reload();
  };
  const done = (text: string, returned: Assignment | null = null) => {
    setDialog(null);
    damage.offer(returned);
    setNotice(text);
    reload();
  };
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) reload();
  };
  async function collect(request: CustodyRequest) {
    if (!request.assignment_id) return;
    setOpening(request.id);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.getAssignment(client, request.assignment_id!));
    setOpening(null);
    if (outcome.ok) setDialog({ kind: 'return', assignment: outcome.data });
    else setFailure(outcome.failure);
  }

  const name = (id: string) => directory.name(id) || t('common.unknownEmployee');
  const what = (request: CustodyRequest) => t(`request.${request.kind}`, { what: request.asset_name ?? typeName(request.custody_type) });
  const actions = (request: CustodyRequest) => (
    <>
      {mayManage && request.status === 'APPROVED' && me.state.status !== 'loading' ? (
        <>
          {request.employee_id === myId ? (
            <p className="max-w-60 text-xs text-muted-foreground">{t('own.note')}</p>
          ) : request.kind === 'ISSUE' ? (
            <RowButton icon={UserPlusIcon} label={t('assets.assign')} onClick={() => setDialog({ kind: 'assign', request })} />
          ) : (
            <RowButton
              icon={UndoIcon}
              label={opening === request.id ? t('common.loading') : t('requests.collect')}
              disabled={opening !== null}
              onClick={() => void collect(request)}
            />
          )}
          <RowButton icon={CircleMinusIcon} label={t('requests.close')} onClick={() => setDialog({ kind: 'withdraw', request })} />
        </>
      ) : null}
      {request.approval_request_id && request.status !== 'APPROVED' ? (
        <Link
          href={APPROVALS_PATHS.request(request.approval_request_id)}
          className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
        >
          {t('requests.openApproval')}
        </Link>
      ) : null}
    </>
  );

  const caption = t('requests.caption');
  return (
    <>
      <PageHeader title={t('requests.title')} subtitle={t('requests.subtitle')} />
      <CustodyTabs current={CUSTODY_PATHS.requests} />
      <Notice text={notice} />
      {damage.offerNote}
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <FilterTabs
        label={t('requests.filter')}
        tabs={VIEWS.map(({ key, count }) => ({ key, label: count && counts ? `${t(`requests.view.${key}`)} (${counts[count]})` : t(`requests.view.${key}`) }))}
        value={view}
        onChange={(next) => {
          setView(next);
          setNotice(null);
          damage.offer(null);
        }}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={InboxIcon} title={t(`requests.empty.${view}`)} description={t('requests.emptyHint')} />
      ) : (
        <>
          {narrow ? (
            <ul aria-label={caption} className="flex flex-col gap-3">
              {list.items.map((request) => (
                <li key={request.id} className="flex min-w-0 flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <h2 className="font-semibold wrap-anywhere">{what(request)}</h2>
                    <RequestBadge status={request.status} kind={request.kind} />
                  </div>
                  <Link href={`${PEOPLE_PATHS.employee(request.employee_id)}?tab=custody`} className="inline-flex min-h-11 items-center self-start text-primary underline-offset-4 hover:underline">
                    {name(request.employee_id)}
                  </Link>
                  <p>{t(request.kind === 'ISSUE' ? 'request.wanted' : 'request.back', { date: dates.civil(request.wanted_on) })}</p>
                  {request.expected_return_on ? <p>{t('request.until', { date: dates.civil(request.expected_return_on) })}</p> : null}
                  {request.reason ? <p className="whitespace-pre-line wrap-anywhere">{request.reason}</p> : null}
                  <CloseReason request={request} />
                  <div className="flex flex-wrap gap-2 empty:hidden">{actions(request)}</div>
                </li>
              ))}
            </ul>
          ) : (
            <TableRegion label={caption}>
              <table className="w-full text-sm">
                <caption className="sr-only">{caption}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('field.employee')}</th>
                    <th scope="col" className={thClasses}>{t('requests.what')}</th>
                    <th scope="col" className={thClasses}>{t('requests.when')}</th>
                    <th scope="col" className={thClasses}>{t('ask.reason')}</th>
                    <th scope="col" className={thClasses}>{t('col.status')}</th>
                    <th scope="col" className={thClasses}>
                      <span className="sr-only">{t('col.actions')}</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {list.items.map((request) => (
                    <tr key={request.id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        <Link href={`${PEOPLE_PATHS.employee(request.employee_id)}?tab=custody`} className="text-primary underline-offset-4 hover:underline">
                          {name(request.employee_id)}
                        </Link>
                      </th>
                      <td className={tdClasses}>
                        {what(request)}
                        {request.asset_code ? (
                          <span className="block text-xs text-muted-foreground">
                            <Ltr>{request.asset_code}</Ltr>
                          </span>
                        ) : null}
                      </td>
                      <td className={tdClasses}>
                        {dates.civil(request.wanted_on)}
                        {request.expected_return_on ? (
                          <span className="block text-xs text-muted-foreground">{t('request.until', { date: dates.civil(request.expected_return_on) })}</span>
                        ) : null}
                      </td>
                      <td className={`${tdClasses} max-w-64 min-w-40 whitespace-pre-line wrap-anywhere`}>{request.reason ?? '—'}</td>
                      <td className={tdClasses}>
                        <RequestBadge status={request.status} kind={request.kind} />
                        <CloseReason request={request} />
                      </td>
                      <td className={tdClasses}>
                        <div className="flex flex-wrap gap-2">{actions(request)}</div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {dialog?.kind === 'assign' ? (
        <AssignDialog
          request={dialog.request}
          onClose={close}
          onSaved={(assignment) => done(t('done.assigned', { name: assignment.asset_name, employee: name(assignment.employee_id) }))}
        />
      ) : null}
      {dialog?.kind === 'return' ? (
        <ReturnDialog assignment={dialog.assignment} onClose={close} onSaved={(assignment) => done(t(returnedText(assignment), { name: assignment.asset_name }), assignment)} />
      ) : null}
      {dialog?.kind === 'withdraw' ? <WithdrawDialog request={dialog.request} byHr={dialog.request.employee_id !== myId} onClose={close} onSaved={() => done(t('done.requestClosed'))} /> : null}
      {damage.dialog}
    </>
  );
}
