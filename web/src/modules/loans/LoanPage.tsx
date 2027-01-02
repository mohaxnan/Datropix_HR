import { BadgeCheckIcon, CalendarClockIcon, CircleMinusIcon, HandCoinsIcon, HandHeartIcon, ListRestartIcon, type LucideIcon, MessageSquarePlusIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { mayListRoute } from '@/app/routePermissions';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useTellMenuPlace } from '@/lib/menuPlace';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { CancelLoanDialog, PostponeDialog, RescheduleDialog } from './ChangeDialogs';
import { ChangeRequestDialog } from './ChangeRequestDialog';
import { ChangeRequests } from './ChangeRequests';
import { AskConsent, ConsentAnswers } from './ConsentAnswers';
import { ConsentPage } from './ConsentPage';
import { CorrectPayoutDialog } from './CorrectPayoutDialog';
import { EndRequestDialog } from './EndRequestDialog';
import { ForgiveDialog } from './ForgiveDialog';
import { ForgivenNote } from './ForgivenNote';
import { ForgivingFound } from './ForgivingFound';
import { useMayForgive } from './file/useHolders';
import { LoanConsentNote, goToPapers } from './LoanConsent';
import { loansApi } from './loansApi';
import { LoanPapers, RequestFiles, mayOpenPapers } from './LoanPapers';
import { LoanFacts, PayoutFacts, Schedule, StageNote } from './LoanSections';
import { LoanTimeline } from './LoanTimeline';
import { loanActions, payoutWayChange, recordActions } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { EarlySettlement, Loan, LoanChangeRequest, LoanForgiving } from './loanTypes';
import { LOANS_PATHS, readConsentPath, readLoanPath } from './paths';
import { PayoutDialog } from './PayoutDialog';
import { PayoutWayDialog } from './PayoutWay';
import { SettleDialog } from './SettleDialog';
import type { FileResult } from './settlementFiles';
import { useDoneText } from './useDoneText';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';
import { usePayoutRun } from './usePayoutRun';

/** `/loans/<id>` and `/loans/<id>/consent`: the id comes from the path. */
export function LoanRoutePage() {
  const pathname = usePathname();
  const asked = readConsentPath(pathname);
  const id = readLoanPath(pathname);
  if (asked) return <ConsentPage id={asked} />;
  return id ? <LoanPage id={id} /> : <NotFoundPage />;
}

/** One loan: where it stands, what can be done about it, the summary, the payout and the schedule. */
export function LoanPage({ id }: { id: string }) {
  const client = useApiClient();
  const load = useApiLoad(() => loansApi.get(client, id), [client, id]);
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  return <LoanView key={id} loan={load.state.data} onChange={load.setData} />;
}

type Action = keyof ReturnType<typeof loanActions>;

/** The last steps of a loan: never the main button. */
const ENDS: readonly Action[] = ['cancel', 'forgive'];

/** In the order they are shown; the first one that applies is the main button, never one that ends the loan. */
const ACTIONS: ReadonlyArray<{ action: Action; label: string; icon: LucideIcon }> = [
  { action: 'disburse', label: 'payout.open', icon: HandCoinsIcon },
  { action: 'cancel', label: 'cancel.open', icon: CircleMinusIcon },
  { action: 'settle', label: 'settle.open', icon: BadgeCheckIcon },
  { action: 'postpone', label: 'postpone.open', icon: CalendarClockIcon },
  { action: 'reschedule', label: 'reschedule.open', icon: ListRestartIcon },
  { action: 'forgive', label: 'forgive.open', icon: HandHeartIcon },
  { action: 'requestChange', label: 'change.request', icon: MessageSquarePlusIcon },
];

function LoanView({ loan, onChange }: { loan: Loan; onChange: (loan: Loan) => void }) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const client = useApiClient();
  const permissions = usePermissions();
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory();
  const me = useMyEmployee();
  const [dialog, setDialog] = useState<Action | null>(null);
  const pathname = usePathname();
  const repeated = new URLSearchParams(useLocationSearch()).get('repeated');
  const [notice, setNotice] = useState<{ text: string; tone: 'success' | 'warning' } | null>(() => (repeated ? { text: t(repeated === 'changed' ? 'request.alreadyChanged' : 'request.already'), tone: repeated === 'changed' ? 'warning' : 'success' } : null));
  // It is said once: loading the page again or sharing its address does not say it again (q1045-5).
  useEffect(() => {
    if (repeated) navigate(`${pathname}${window.location.hash}`, { replace: true });
  }, [repeated, pathname]);
  /** Grows with every change made here: the requests and the history are read again. */
  const [revision, setRevision] = useState(0);
  const changes = useApiLoad(() => loansApi.changeRequests(client, loan.id), [client, loan.id, revision]);
  const requests = changes.state.status === 'ready' ? changes.state.data.items : [];
  /** An early payment must close the employee's approved request; without the link it could be recorded twice. */
  const approvedSettle = requests.find((request) => request.kind === 'SETTLE' && request.status === 'APPROVED') ?? null;
  const [answering, setAnswering] = useState<LoanChangeRequest | null>(null);
  const [correcting, setCorrecting] = useState(false);
  const [changingWay, setChangingWay] = useState(false);
  const payoutRun = usePayoutRun(loan, revision);
  const doneText = useDoneText();
  /** The approved early payment that is being closed or withdrawn. */
  const [ending, setEnding] = useState<LoanChangeRequest | null>(null);

  const name = directory.name(loan.employee_id) || t('common.unknownEmployee');
  // Until it is known whose loan this is, nothing is offered: nobody acts on their own loan.
  const known = me.state.status === 'ready';
  const own = me.state.status === 'ready' && me.state.data.employee_id === loan.employee_id;
  // The address of a loan is the same for its owner and for who manages loans.
  useTellMenuPlace(own ? LOANS_PATHS.mine : null);
  const opensPapers = mayOpenPapers(permissions.can);
  const change = known ? payoutWayChange(loan, { own, can: permissions.can, run: payoutRun }) : null;
  const allowed = loanActions(loan, { own, can: permissions.can });
  // Nor is it cancelled while a run that was sent pays it: the reason stands beside the way it is paid out.
  const mayForgive = useMayForgive(loan, allowed.forgive, revision);
  const actions = { ...allowed, forgive: mayForgive, cancel: allowed.cancel && !(payoutRun?.known && !payoutRun.open) };
  // One open request at a time; until the requests are read, asking for another is not offered.
  const mayAsk = changes.state.status === 'ready' && !requests.some((request) => request.status === 'PENDING');
  const mightAct = [true, false].some((mine) => Object.values(loanActions(loan, { own: mine, can: permissions.can })).some(Boolean));
  const staffList = !own && mayListRoute(LOANS_PATHS.manage, permissions.can);
  const { correctPayout, endRequest } = recordActions(loan, { own, can: permissions.can });

  function close() {
    setDialog(null);
    setCorrecting(false);
    setChangingWay(false);
    setEnding(null);
  }

  /** The loan as it is now, behind the open dialog. */
  async function readAgain() {
    const outcome = await callApi(() => loansApi.get(client, loan.id));
    if (outcome.ok) onChange(outcome.data);
    setRevision((current) => current + 1);
  }

  function openDialog(action: Action) {
    setAnswering(action === 'settle' ? approvedSettle : null);
    setDialog(action);
  }

  function saved(next: Loan, text: string, tone?: 'warning') {
    onChange(next);
    done(text, tone);
  }

  function done(text: string, tone: 'success' | 'warning' = 'success') {
    close();
    setNotice({ text, tone });
    setRevision((current) => current + 1);
  }

  const settled = (result: EarlySettlement, problem: FileResult | null, changed: boolean) => saved(result.loan, doneText.settled(result, problem, 'inFile', changed), problem || changed ? 'warning' : undefined);
  const forgiven = (result: LoanForgiving, changed: boolean, held: readonly number[]) => saved(result.loan, doneText.forgiven(held, result, changed && 'otherReason'), changed ? 'warning' : undefined);
  const paidOut = (next: Loan) => saved(next, doneText.paidOut(loan, next));
  const wayChanged = (next: Loan) => saved(next, doneText.wayChanged(loan, next));

  /** The months the server moved them to. */
  function postponed(next: Loan, seqs: readonly number[]) {
    const moves = next.installments
      .filter((item) => seqs.includes(item.seq))
      .map((item) => t('postpone.moved', { seq: item.seq, month: monthLabel(item.due_month) }));
    saved(next, [t('postpone.done'), ...moves].join(' '));
  }

  // Without his consent the server refuses the payout: nobody is told to pay him now, and it is not the main button.
  const consent = loan.consent_check?.state;
  const payoutStopped = loan.stage === 'AWAITING_PAYOUT' && (consent === 'MISSING' || consent === 'REFUSED');
  const main = payoutStopped ? undefined : ACTIONS.find(({ action }) => actions[action])?.action;
  const waits: Partial<Record<Action, boolean>> = { requestChange: !mayAsk, settle: changes.state.status !== 'ready' };
  const offered = known ? ACTIONS.filter(({ action }) => actions[action] && !waits[action]) : [];
  const dialogProps = { loan, onClose: close, onRefused: () => void readAgain() };

  return (
    <>
      <PageHeader
        title={t('detail.title', { kind: typeName(loan), name })}
        subtitle={
          <Link href={staffList ? LOANS_PATHS.manage : LOANS_PATHS.mine} className="text-primary underline-offset-4 hover:underline">
            {staffList ? t('detail.back') : t('detail.backMine')}
          </Link>
        }
        actions={
          offered.length > 0
            ? offered.map(({ action, label, icon: Icon }) => (
                <Button key={action} type="button" variant={action === main && !ENDS.includes(action) ? 'default' : 'outline'} onClick={() => openDialog(action)}>
                  <Icon aria-hidden="true" />
                  {t(label)}
                </Button>
              ))
            : null
        }
      />
      <Notice text={notice?.text ?? null} tone={notice?.tone} />
      {known && !own && dialog !== 'forgive' ? <ForgivingFound loan={loan} className="mb-4" /> : null}
      {me.state.status === 'failed' && mightAct ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('detail.ownerUnknown')}{' '}
          <button type="button" className="underline underline-offset-4" onClick={me.reload}>
            {t('detail.ownerRetry')}
          </button>
        </InlineMessage>
      ) : null}
      {(known && (own || !payoutStopped)) || loan.stage === 'AWAITING_APPROVAL' ? <StageNote loan={loan} own={own} run={payoutRun} /> : null}
      <ForgivenNote loan={loan} own={own} className="mb-4" />
      {known && loan.consent_check ? (
        <LoanConsentNote
          check={loan.consent_check}
          stage={loan.stage}
          own={own}
          onPapers={opensPapers ? goToPapers : undefined}
          answerAt={LOANS_PATHS.consent(loan.id)}
          className="mb-4"
        >
          <ConsentAnswers loanId={loan.id} state={loan.consent_check.state} own={own} revision={revision} />
          {loan.consent_check.state === 'MISSING' && !own && permissions.can(PERMISSION.loansRequestOnBehalf) ? (
            <AskConsent loanId={loan.id} name={name} onChanged={() => void readAgain()} />
          ) : null}
        </LoanConsentNote>
      ) : null}
      <LoanFacts loan={loan} />
      <PayoutFacts loan={loan} run={payoutRun} change={change} onChangeWay={() => setChangingWay(true)} onCorrect={known && correctPayout ? () => setCorrecting(true) : null} />
      {known ? <LoanPapers loan={loan} name={name} own={own} onClosed={() => void readAgain()} /> : null}
      {known ? <RequestFiles loan={loan} name={name} own={own} onClosed={() => void readAgain()} /> : null}
      <Schedule loan={loan} run={payoutRun} />
      {known && (loan.stage === 'REPAYING' || requests.length > 0) ? (
        <ChangeRequests
          state={changes.state}
          own={own}
          onRetry={changes.reload}
          onRecord={
            actions.settle
              ? (request) => {
                  setAnswering(request);
                  setDialog('settle');
                }
              : null
          }
          onEnd={endRequest ? setEnding : null}
        />
      ) : null}
      <LoanTimeline id={loan.id} revision={revision} />

      {correcting && loan.disbursement ? (
        <CorrectPayoutDialog {...dialogProps} record={loan.disbursement} onSaved={(next) => saved(next, t('correct.done'))} />
      ) : null}
      {changingWay ? <PayoutWayDialog {...dialogProps} run={payoutRun} onSaved={wayChanged} /> : null}
      {ending && endRequest ? (
        <EndRequestDialog
          {...dialogProps}
          request={ending}
          how={endRequest}
          onEnded={() => done(t(endRequest === 'close' ? 'closeRequest.done' : 'withdraw.done'))}
        />
      ) : null}
      {dialog === 'disburse' ? <PayoutDialog {...dialogProps} name={name} onSaved={paidOut} /> : null}
      {dialog === 'cancel' ? <CancelLoanDialog {...dialogProps} run={payoutRun} onSaved={(next) => saved(next, t('cancel.done'))} /> : null}
      {dialog === 'postpone' ? <PostponeDialog {...dialogProps} onSaved={postponed} /> : null}
      {dialog === 'reschedule' ? <RescheduleDialog {...dialogProps} onSaved={(next) => saved(next, t('reschedule.done'))} /> : null}
      {dialog === 'settle' ? (
        <SettleDialog
          {...dialogProps}
          // A request keeps its link even when it is closed meanwhile: the server then refuses a second payment.
          answers={answering ?? approvedSettle}
          requests={changes.state.status}
          onReadRequests={changes.reload}
          onSettled={settled}
        />
      ) : null}
      {dialog === 'forgive' ? <ForgiveDialog {...dialogProps} requestWaits={approvedSettle !== null} onForgiven={forgiven} /> : null}
      {dialog === 'requestChange' ? <ChangeRequestDialog {...dialogProps} mayPay={!approvedSettle} onSent={() => done(t('change.sent'))} /> : null}
    </>
  );
}
