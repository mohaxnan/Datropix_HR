import { InboxIcon, PartyPopperIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { LeaveFactsLine, LeaveTypeNamesProvider, isLeaveApproval } from '@/modules/leave/LeaveApprovalDetails';
import { CorrectionFactsLine, isCorrectionApproval } from '@/modules/time/CorrectionApprovalDetails';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { shortRef } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import type { ApprovalRequest, Decision, RequestType } from './approvalsTypes';
import {
  FilterTabs,
  LoadMore,
  Ltr,
  Notice,
  NotSet,
  OverdueBadge,
  TableRegion,
  isOverdue,
  tdClasses,
  thClasses,
  useMemberLabel,
  usePick,
} from './approvalsUi';
import { DelegationsPanel } from './DelegationsPanel';
import { useNarrow } from './designer/designerUi';
import { ApproveRefused } from './ApproveRefused';
import { APPROVALS_PATHS } from './paths';
import { SentForLine, useSentForName } from './forWhom';
import { DecisionDialog } from './RequestDialogs';
import { RequestFactsLine, SeveritiesOnce } from './requestFactsUi';
import { isLeaveChangeApproval } from '@/modules/leave/leaveChangeModel';
import { eventKey } from './stepRecord';
import { usePaged } from './usePaged';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type Tab = 'pending' | 'overdue' | 'decided' | 'delegations';

const DECISIONS = [
  { decision: 'APPROVE', key: 'approve' },
  { decision: 'RETURN', key: 'return' },
  { decision: 'REJECT', key: 'reject' },
] as const satisfies ReadonlyArray<{ decision: Decision; key: string }>;

/** A leave, or a change of one (T-0153): its line starts with the leave type. */
const namesALeave = (request: ApprovalRequest) => isLeaveApproval(request) || isLeaveChangeApproval(request);

/** Leave type names are loaded only when the inbox holds leave requests. */
function MaybeLeaveNames({ enabled, children }: { enabled: boolean; children: ReactNode }) {
  return enabled ? <LeaveTypeNamesProvider>{children}</LeaveTypeNamesProvider> : <>{children}</>;
}

/** `/approvals` — requests waiting for my decision (oldest first), my past decisions, my delegations. */
export function InboxPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [tab, setTab] = useState<Tab>('pending');
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const typeList = types.state.status === 'ready' ? types.state.data.items : [];

  return (
    <>
      <PageHeader title={t('inbox.title')} subtitle={t('inbox.subtitle')} />
      <FilterTabs
        label={t('inbox.title')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'pending', label: t('inbox.tab.pending') },
          { key: 'overdue', label: t('inbox.tab.overdue') },
          { key: 'decided', label: t('inbox.tab.decided') },
          { key: 'delegations', label: t('inbox.tab.delegations') },
        ]}
      />
      {tab === 'pending' || tab === 'overdue' ? (
        <SeveritiesOnce>
          <PendingList overdueOnly={tab === 'overdue'} types={typeList} />
        </SeveritiesOnce>
      ) : tab === 'decided' ? (
        <DecidedList />
      ) : (
        <DelegationsPanel types={typeList} />
      )}
    </>
  );
}

function PendingList({ overdueOnly, types }: { overdueOnly: boolean; types: readonly RequestType[] }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  const sentForName = useSentForName();
  const list = usePaged((cursor) => approvalsApi.listInbox(client, { cursor }), [client]);
  const [deciding, setDeciding] = useState<{ request: ApprovalRequest; decision: Decision } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const narrow = useNarrow();

  if (list.state.status === 'loading') return <LoadingState lines={6} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;

  const rows = list.items.filter((request) => !overdueOnly || isOverdue(request.step_due_at));
  const typeName = (request: ApprovalRequest) => {
    const type = types.find((candidate) => candidate.id === request.request_type_id);
    return type ? pick(type.name_ar, type.name_en) : t('detail.otherType');
  };

  function decided(request: ApprovalRequest, decision: Decision) {
    const index = rows.findIndex((row) => row.id === request.id);
    const next = rows[index + 1] ?? rows[index - 1];
    setDeciding(null);
    setNotice(t(`decide.decided_${decision}`));
    list.update((items) => items.filter((item) => item.id !== request.id));
    // Focus moves to the next row (not to the top of the page) — ux/05 §4.
    requestAnimationFrame(() => {
      const target = next
        ? listRef.current?.querySelector<HTMLElement>(`[data-request-link="${next.id}"]`)
        : null;
      target?.focus();
    });
  }

  // The parts of a row: cells of the table, or a card on a phone (T-0187: there the last column, with the
  // decision buttons, was off the screen).
  const about = (request: ApprovalRequest) => (
    <>
      <Link
        href={APPROVALS_PATHS.request(request.id)}
        data-request-link={request.id}
        className="text-primary underline-offset-4 hover:underline max-sm:inline-flex max-sm:min-h-11 max-sm:items-center"
      >
        {typeName(request)}
      </Link>
      <SentForLine request={request} />
      {namesALeave(request) ? <LeaveFactsLine facts={request.facts} /> : null}
      {isCorrectionApproval(request) ? <CorrectionFactsLine facts={request.facts} /> : null}
      <RequestFactsLine request={request} />
      <span className="block text-xs font-normal text-muted-foreground">
        <Ltr>{shortRef(request.id)}</Ltr>
        {request.current_step ? ` · ${t('detail.stepLabel', { n: request.current_step })}` : ''}
      </span>
    </>
  );
  const due = (request: ApprovalRequest) => (
    <div className="flex flex-col items-start gap-1">
      {request.step_due_at ? dates.instant(request.step_due_at) : <NotSet />}
      {isOverdue(request.step_due_at) ? <OverdueBadge /> : null}
    </div>
  );
  const buttons = (request: ApprovalRequest) => {
    const name = sentForName(request);
    const said = (key: (typeof DECISIONS)[number]['key']) => {
      const action = t(`decide.${key}Row`, { number: shortRef(request.id) });
      return name ? t('decide.rowFor', { action, name }) : action;
    };
    return (
      <div className="flex flex-wrap gap-2">
        {DECISIONS.filter(({ decision }) => decision !== 'APPROVE' || !request.approve_refusal).map(({ decision, key }) => (
          <Button
            key={decision}
            type="button"
            size="sm"
            variant={decision === 'APPROVE' ? 'default' : 'outline'}
            className="max-sm:h-11"
            aria-label={said(key)}
            onClick={() => setDeciding({ request, decision })}
          >
            {t(`decide.${key}`)}
          </Button>
        ))}
        <ApproveRefused request={request} mayReturn compact />
      </div>
    );
  };

  return (
    <>
      <Notice text={notice} />
      {rows.length === 0 ? (
        <EmptyState
          icon={overdueOnly ? InboxIcon : PartyPopperIcon}
          title={t('inbox.emptyTitle')}
          description={overdueOnly ? t('inbox.emptyOverdue') : t('inbox.empty')}
        />
      ) : (
        <MaybeLeaveNames enabled={rows.some(namesALeave)}>
        <div ref={listRef}>
        {narrow ? (
          <ul aria-label={t('inbox.caption')} className="flex flex-col gap-3">
            {rows.map((request) => (
              <li key={request.id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm">
                <div className="break-words font-medium">{about(request)}</div>
                <dl className="grid grid-cols-2 gap-3">
                  <div className="col-span-2">
                    <dt className="text-xs text-muted-foreground">{t('inbox.col.requester')}</dt>
                    <dd>{member(request.requester_membership_id, request.requester)}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">{t('inbox.col.submitted')}</dt>
                    <dd>{dates.instant(request.submitted_at)}</dd>
                  </div>
                  <div>
                    <dt className="text-xs text-muted-foreground">{t('inbox.col.due')}</dt>
                    <dd>{due(request)}</dd>
                  </div>
                </dl>
                {buttons(request)}
              </li>
            ))}
          </ul>
        ) : (
        <TableRegion label={t('inbox.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('inbox.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('inbox.col.request')}</th>
                <th scope="col" className={thClasses}>{t('inbox.col.requester')}</th>
                <th scope="col" className={thClasses}>{t('inbox.col.submitted')}</th>
                <th scope="col" className={thClasses}>{t('inbox.col.due')}</th>
                <th scope="col" className={thClasses}>{t('inbox.col.actions')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((request) => (
                <tr key={request.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{about(request)}</th>
                  <td className={tdClasses}>{member(request.requester_membership_id, request.requester)}</td>
                  <td className={tdClasses}>{dates.instant(request.submitted_at)}</td>
                  <td className={tdClasses}>{due(request)}</td>
                  <td className={tdClasses}>{buttons(request)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
        )}
        </div>
        </MaybeLeaveNames>
      )}
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {deciding ? (
        <DecisionDialog
          request={deciding.request}
          decision={deciding.decision}
          label={shortRef(deciding.request.id)}
          onClose={() => setDeciding(null)}
          onStale={() => {
            setDeciding(null);
            setNotice(null);
            list.reload();
          }}
          onDecided={() => decided(deciding.request, deciding.decision)}
        />
      ) : null}
    </>
  );
}

function DecidedList() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const list = usePaged((cursor) => approvalsApi.listMyHistory(client, { cursor }), [client]);

  if (list.state.status === 'loading') return <LoadingState lines={6} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) {
    return <EmptyState icon={InboxIcon} title={t('inbox.tab.decided')} description={t('inbox.decidedEmpty')} />;
  }
  return (
    <>
      <TableRegion label={t('inbox.decidedCaption')}>
        <table className="stack-table w-full text-sm">
          <caption className="sr-only">{t('inbox.decidedCaption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('inbox.decidedCol.when')}</th>
              <th scope="col" className={thClasses}>{t('inbox.decidedCol.what')}</th>
              <th scope="col" className={thClasses}>{t('inbox.decidedCol.request')}</th>
              <th scope="col" className={thClasses}>{t('inbox.decidedCol.comment')}</th>
            </tr>
          </thead>
          <tbody>
            {list.items.map((entry) => (
              <tr key={entry.id} className="border-t border-border">
                <td data-label={t('inbox.decidedCol.when')} className={tdClasses}>
                  <time dateTime={entry.occurred_at}>{dates.instant(entry.occurred_at)}</time>
                </td>
                <th scope="row" className={thClasses}>
                  {t(eventKey(entry))}
                </th>
                <td data-label={t('inbox.decidedCol.request')} className={tdClasses}>
                  <Link href={APPROVALS_PATHS.request(entry.request_id)} className="text-primary underline-offset-4 hover:underline">
                    <Ltr>{shortRef(entry.request_id)}</Ltr>
                  </Link>
                </td>
                <td data-label={t('inbox.decidedCol.comment')} className={tdClasses}>{entry.comment ?? <NotSet />}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </TableRegion>
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
    </>
  );
}
