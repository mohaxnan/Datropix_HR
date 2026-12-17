import { BadgeCheckIcon, CircleMinusIcon, HandIcon, PackageIcon, PlusIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Notice } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { useMyEmployee } from '@/modules/time/timeUi';
import { DamageCard } from './DamageCasesPage';
import { ReceiptDialog } from './ReceiptDialog';
import { AskDialog, WithdrawDialog } from './RequestDialogs';
import { AcceptedWordingButton } from './UndertakingDialogs';
import { custodyApi } from './custodyApi';
import { stageOf } from './custodyModel';
import type { Assignment, CustodyRequest, CustodyStage, DamageCase } from './custodyTypes';
import { AssignmentCard, AssignmentPapers, CloseReason, DisputeNote, RequestBadge, useTypeName } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

/** `/custody/mine`: what waits for his confirmation, what he holds, what he asked for, what he gave back. */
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

type MyDialog = { kind: 'receipt' | 'giveBack'; assignment: Assignment } | { kind: 'ask' } | { kind: 'withdraw'; request: CustodyRequest };

function MyCustody({ employeeId }: { employeeId: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const items = usePaged((cursor) => custodyApi.listAssignments(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const damage = usePaged((cursor) => custodyApi.listDamageCases(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const requests = usePaged((cursor) => custodyApi.listRequests(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [dialog, setDialog] = useState<MyDialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayAsk = can(PERMISSION.custodyRequestSubmit);

  const reload = () => {
    items.reload();
    requests.reload();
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

  const at = (...stages: CustodyStage[]) => items.items.filter((item) => stages.includes(stageOf(item)));
  const waiting = at('AWAITING_RECEIPT');
  const disputed = at('DISPUTED');
  const held = at('HELD', 'RETURN_DUE');
  const past = at('RETURNED', 'CANCELLED', 'SETTLED');
  /** He asked already to give this item back, and it waits for the collection. */
  const askedBack = (item: Assignment) => requests.items.some((request) => request.assignment_id === item.id && request.status === 'APPROVED');

  return (
    <>
      <PageHeader
        title={t('mine.title')}
        subtitle={t('mine.subtitle')}
        actions={
          mayAsk ? (
            <Button type="button" className="max-sm:h-11 max-sm:w-full" onClick={() => setDialog({ kind: 'ask' })}>
              <PlusIcon aria-hidden="true" />
              {t('ask.open')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {items.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : items.state.status === 'failed' ? (
        <ApiFailureState failure={items.state.failure} onRetry={items.reload} />
      ) : (
        <div className="flex flex-col gap-8">
          <MyDamage cases={damage} />
          {waiting.length > 0 ? (
            <Section title={t('mine.waitingTitle')} count={waiting.length}>
              {waiting.map((item) => (
                <AssignmentCard key={item.id} item={item} own highlight>
                  <Button type="button" className="max-sm:h-11 max-sm:w-full" onClick={() => setDialog({ kind: 'receipt', assignment: item })}>
                    <BadgeCheckIcon aria-hidden="true" />
                    {t('mine.review')} <span className="sr-only">{item.asset_name}</span>
                  </Button>
                </AssignmentCard>
              ))}
            </Section>
          ) : null}
          {disputed.length > 0 ? (
            <Section title={t('mine.disputedTitle')} count={disputed.length} hint={t('mine.disputedHint')}>
              {disputed.map((item) => (
                <AssignmentCard key={item.id} item={item} own>
                  <DisputeNote assignment={item} own />
                </AssignmentCard>
              ))}
            </Section>
          ) : null}
          {held.length > 0 ? (
            <Section title={t('mine.heldTitle')} count={held.length}>
              {held.map((item) => (
                <AssignmentCard key={item.id} item={item} own>
                  {askedBack(item) ? (
                    <p className="w-full text-sm text-muted-foreground">{t('mine.returnAsked')}</p>
                  ) : mayAsk && requests.state.status === 'ready' ? (
                    <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={() => setDialog({ kind: 'giveBack', assignment: item })}>
                      <HandIcon aria-hidden="true" />
                      {t('mine.giveBack')} <span className="sr-only">{item.asset_name}</span>
                    </Button>
                  ) : null}
                  <AssignmentPapers assignment={item} />
                  <AcceptedWordingButton assignment={item} />
                </AssignmentCard>
              ))}
            </Section>
          ) : waiting.length + disputed.length === 0 ? (
            <EmptyState icon={PackageIcon} title={t('mine.emptyTitle')} description={t('mine.empty')} />
          ) : null}
          <MyRequests requests={requests} onWithdraw={(request) => setDialog({ kind: 'withdraw', request })} />
          {past.length > 0 ? (
            <Section title={t('mine.pastTitle')}>
              {past.map((item) => (
                <AssignmentCard key={item.id} item={item} own>
                  <AssignmentPapers assignment={item} />
                  <AcceptedWordingButton assignment={item} />
                </AssignmentCard>
              ))}
            </Section>
          ) : null}
          <LoadMore hasMore={items.hasMore} loading={items.loadingMore} failure={items.moreFailure} onClick={() => void items.loadMore()} />
        </div>
      )}
      {dialog?.kind === 'receipt' ? (
        <ReceiptDialog
          assignment={dialog.assignment}
          onClose={close}
          onSaved={(saved) => done(t(stageOf(saved) === 'DISPUTED' ? 'done.disputed' : 'done.acknowledged', { name: saved.asset_name }))}
        />
      ) : null}
      {dialog?.kind === 'ask' ? <AskDialog onClose={close} onSaved={() => done(t('done.asked'))} /> : null}
      {dialog?.kind === 'giveBack' ? (
        <AskDialog assignment={dialog.assignment} onClose={close} onSaved={() => done(t('done.returnAsked', { name: dialog.assignment.asset_name }))} />
      ) : null}
      {dialog?.kind === 'withdraw' ? <WithdrawDialog request={dialog.request} onClose={close} onSaved={() => done(t('done.withdrawn'))} /> : null}
    </>
  );
}

function Section({ title, count, hint, children }: { title: string; count?: number; hint?: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <h2 id={id} className="text-lg font-semibold">
        {title}
        {count ? <span className="font-normal text-muted-foreground"> ({count})</span> : null}
      </h2>
      {hint ? <p className="text-sm text-muted-foreground">{hint}</p> : null}
      <ul className="grid gap-3 lg:grid-cols-2">{children}</ul>
    </section>
  );
}

/** Items that came back damaged, lost or incomplete: what the company asks for, and until when he may object. */
function MyDamage({ cases }: { cases: ReturnType<typeof usePaged<DamageCase>> }) {
  const { t } = useCustodyTranslation();
  if (cases.state.status === 'loading') return null;
  if (cases.state.status === 'failed') {
    return cases.state.failure.kind === 'denied' ? null : <ApiFailureState failure={cases.state.failure} onRetry={cases.reload} headingLevel={3} />;
  }
  if (cases.items.length === 0) return null;
  return (
    <div className="flex flex-col gap-3">
      <Section title={t('damage.mineTitle')}>
        {cases.items.map((item) => (
          <DamageCard key={item.id} item={item} own />
        ))}
      </Section>
      <LoadMore hasMore={cases.hasMore} loading={cases.loadingMore} failure={cases.moreFailure} onClick={() => void cases.loadMore()} />
    </div>
  );
}

function MyRequests({ requests, onWithdraw }: { requests: ReturnType<typeof usePaged<CustodyRequest>>; onWithdraw: (request: CustodyRequest) => void }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  const typeName = useTypeName();
  if (requests.state.status === 'loading') return <LoadingState lines={2} />;
  if (requests.state.status === 'failed') {
    return requests.state.failure.kind === 'denied' ? null : <ApiFailureState failure={requests.state.failure} onRetry={requests.reload} headingLevel={3} />;
  }
  if (requests.items.length === 0) return null;
  const what = (request: CustodyRequest) => request.asset_name ?? typeName(request.custody_type);
  return (
    <div className="flex flex-col gap-3">
      <Section title={t('mine.requestsTitle')}>
        {requests.items.map((request) => (
          <li key={request.id} className="flex min-w-0 flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <h3 className="font-semibold wrap-anywhere">{t(`request.${request.kind}`, { what: what(request) })}</h3>
              <RequestBadge status={request.status} kind={request.kind} />
            </div>
            <p className="text-muted-foreground">{t(request.kind === 'ISSUE' ? 'request.wanted' : 'request.back', { date: dates.civil(request.wanted_on) })}</p>
            {request.reason ? <p className="whitespace-pre-line wrap-anywhere">{request.reason}</p> : null}
            <CloseReason request={request} />
            {request.status === 'APPROVED' ? (
              <Button type="button" size="sm" variant="outline" className="self-start max-sm:h-11" onClick={() => onWithdraw(request)}>
                <CircleMinusIcon aria-hidden="true" />
                {t('withdraw.open')} <span className="sr-only">{what(request)}</span>
              </Button>
            ) : null}
            {request.approval_request_id && (request.status === 'PENDING' || request.status === 'REJECTED') ? (
              <Link
                href={APPROVALS_PATHS.request(request.approval_request_id)}
                className="inline-flex min-h-11 items-center self-start text-primary underline-offset-4 hover:underline sm:min-h-0"
              >
                {t(request.status === 'PENDING' ? 'request.follow' : 'request.why')}
              </Link>
            ) : null}
          </li>
        ))}
      </Section>
      <LoadMore hasMore={requests.hasMore} loading={requests.loadingMore} failure={requests.moreFailure} onClick={() => void requests.loadMore()} />
    </div>
  );
}
