import { HandCoinsIcon, HandHeartIcon, ListRestartIcon, type LucideIcon, PlusIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { RecordPapers } from '@/components/attachments/RecordPapers';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { RiyalText } from '@/modules/payroll/RiyalText';
import { LoanDetails } from '@/modules/payroll/run/loans/LoanDetails';
import { CancelLoanDialog, RescheduleDialog } from '../ChangeDialogs';
import { ForgiveDialog } from '../ForgiveDialog';
import { ForgivingFound } from '../ForgivingFound';
import { LOAN_PAPER_OWNER_TYPE, RequestFilesButton, hasRequestFiles, mayOpenPapers } from '../LoanPapers';
import { AddToLoanDialog } from '../LoanWords';
import { loansApi } from '../loansApi';
import { loanActions, payoutWayChange } from '../loansModel';
import type { Loan, LoanChangeRequest } from '../loanTypes';
import { PayoutDialog } from '../PayoutDialog';
import { PayoutWayDialog } from '../PayoutWay';
import { SettleDialog } from '../SettleDialog';
import { useDoneText } from '../useDoneText';
import { useLoanTypeName } from '../useLoanTypeName';
import { useLoansTranslation } from '../useLoansTranslation';
import { usePayoutRun } from '../usePayoutRun';
import { Settlements } from './Settlements';
import { useHolders, useMayForgive } from './useHolders';

type Dialog = 'disburse' | 'way' | 'reschedule' | 'add' | 'cancel' | 'settle' | 'forgive';

/**
 * One loan in the employee's file (T-0279 S3): the drawer of the payroll run, with what is done only here. That is another
 * plan, how and when it is paid out, its papers, more guarantors, and what he pays back early (K7). Each by its own right,
 * never on one's own loan.
 */
export function FileLoan({ loan, whose, name, own, known, onLoan, onClose }: { loan: Loan; whose: ReactNode; name: string; own: boolean; /** It is known whose loan it is: until then nothing is offered. */ known: boolean; onLoan: (loan: Loan) => void; onClose: () => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const typeName = useLoanTypeName();
  const doneText = useDoneText();
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [notice, setNotice] = useState<{ text: string; tone: 'success' | 'warning' } | null>(null);
  /** What was done stands at the top of the drawer, and the buttons further down. */
  const said = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (notice) said.current?.scrollIntoView({ block: 'center' });
  }, [notice]);
  const [revision, setRevision] = useState(0);
  const holder = useHolders(loan, revision);
  const payoutRun = usePayoutRun(loan, revision);
  const requests = useApiLoad(() => loansApi.changeRequests(client, loan.id), [client, loan.id, revision]);
  /** An early payment closes his approved request; without the link it could be recorded twice. */
  const approved = requests.state.status === 'ready' ? (requests.state.data.items.find(({ kind, status }) => kind === 'SETTLE' && status === 'APPROVED') ?? null) : null;
  /** The request the dialog opened with: it keeps its link when it is closed meanwhile, and the server refuses a second payment. */
  const [answering, setAnswering] = useState<LoanChangeRequest | null>(null);
  const allowed = loanActions(loan, { own, can });
  const mayForgive = useMayForgive(loan, allowed.forgive, revision);
  const manages = known && !own && can(PERMISSION.loansManage);
  const open = loan.status === 'PENDING' || loan.status === 'ACTIVE';

  async function readAgain() {
    const outcome = await callApi(() => loansApi.get(client, loan.id));
    if (outcome.ok) onLoan(outcome.data);
    setRevision((n) => n + 1);
  }
  function saved(next: Loan, text: string, tone: 'success' | 'warning' = 'success') {
    onLoan(next);
    setDialog(null);
    setNotice({ text, tone });
    setRevision((n) => n + 1);
  }
  const ask = (next: Dialog) => {
    setNotice(null);
    setAnswering(next === 'settle' ? approved : null);
    setDialog(next);
  };
  const actions: ReadonlyArray<{ key: Dialog; label: string; icon?: LucideIcon; may: boolean }> = [
    { key: 'disburse', label: t('payout.open'), icon: HandCoinsIcon, may: known && allowed.disburse },
    { key: 'way', label: t('payout.way.change'), may: known && payoutWayChange(loan, { own, can, run: payoutRun }).may },
    { key: 'reschedule', label: t('reschedule.open'), icon: ListRestartIcon, may: known && allowed.reschedule },
    { key: 'add', label: t('words.add'), icon: PlusIcon, may: manages && open },
    { key: 'cancel', label: t('cancel.open'), may: known && allowed.cancel && !(payoutRun?.known && !payoutRun.open) },
    { key: 'forgive', label: t('forgive.open'), icon: HandHeartIcon, may: known && mayForgive },
  ];
  const offered = actions.filter(({ may }) => may);
  const papers = known && open && (own || mayOpenPapers(can));
  const dialogProps = { loan, onClose: () => setDialog(null), onRefused: () => void readAgain() };
  return (
    <>
      <LoanDetails
        loan={loan}
        run={null}
        inFile={{
          holder,
          payoutMonth: payoutRun?.known ? payoutRun.month : null,
          revision,
          info: (waiting) =>
            offered.length > 0 || papers ? (
              <section aria-label={t('inFile.actions.title')} className="flex flex-col gap-2">
                {waiting && offered.length > 0 ? <p className="text-sm text-muted-foreground">{t('inFile.actions.first')}</p> : null}
                <div className="flex flex-wrap gap-2">
                  {offered.map(({ key, label, icon: Icon }) => (
                    <Button key={key} type="button" variant="outline" className="max-md:h-11" disabled={waiting} aria-haspopup="dialog" onClick={() => ask(key)}>
                      {Icon ? <Icon aria-hidden="true" /> : null}
                      {label}
                    </Button>
                  ))}
                  {papers ? (
                    <RecordPapers
                      ownerType={LOAN_PAPER_OWNER_TYPE}
                      ownerId={loan.id}
                      count={loan.file_count}
                      unusable={loan.unusable_file_count}
                      mayOpen
                      mayAdd
                      mayRemove={manages}
                      title={t('paper.of', { kind: typeName(loan), name })}
                      description={t(own ? 'paper.audienceMine' : 'paper.audience')}
                      field={t('paper.title')}
                      label={t('inFile.papers')}
                      onClosed={() => void readAgain()}
                    />
                  ) : null}
                </div>
                {papers && hasRequestFiles(loan) ? (
                  <div className="flex flex-wrap items-center gap-2 text-sm">
                    <span className="text-muted-foreground">{t('request.files.field')}</span>
                    <RequestFilesButton loan={loan} name={name} own={own} onClosed={() => void readAgain()} />
                  </div>
                ) : null}
              </section>
            ) : null,
          settlements: (waiting) => (
            <Settlements loan={loan} own={own} manages={manages} may={known && allowed.settle} requests={requests.state.status} onReadRequests={requests.reload} waiting={waiting} revision={revision} onAdd={() => ask('settle')} onFiles={() => setRevision((n) => n + 1)} />
          ),
        }}
        whose={
          <>
            {whose}
            {known && !own && dialog !== 'forgive' ? <ForgivingFound loan={loan} /> : null}
            <div ref={said} role="status" className="empty:hidden">
              {notice ? (
                <InlineMessage tone={notice.tone}>
                  <RiyalText>{notice.text}</RiyalText>
                </InlineMessage>
              ) : null}
            </div>
          </>
        }
        name={name}
        own={own}
        editable={manages && loan.stage === 'REPAYING'}
        firstTab="info"
        first={null}
        onLoan={onLoan}
        onSaved={(text) => {
          setNotice(text === null ? null : { text, tone: 'success' });
          setRevision((n) => n + 1);
        }}
        onClose={onClose}
      />
      {dialog === 'disburse' ? <PayoutDialog {...dialogProps} name={name} onSaved={(next) => saved(next, doneText.paidOut(loan, next))} /> : null}
      {dialog === 'way' ? <PayoutWayDialog {...dialogProps} run={payoutRun} onSaved={(next) => saved(next, doneText.wayChanged(loan, next))} /> : null}
      {dialog === 'reschedule' ? <RescheduleDialog {...dialogProps} onSaved={(next) => saved(next, t('reschedule.done'))} /> : null}
      {dialog === 'add' ? <AddToLoanDialog {...dialogProps} onSaved={(next) => saved(next, t('words.done'))} /> : null}
      {dialog === 'cancel' ? <CancelLoanDialog {...dialogProps} run={payoutRun} onSaved={(next) => saved(next, t('cancel.done'))} /> : null}
      {dialog === 'settle' ? (
        <SettleDialog
          {...dialogProps}
          answers={answering ?? approved}
          requests={requests.state.status}
          onReadRequests={requests.reload}
          onSettled={(result, problem, changed) => saved(result.loan, doneText.settled(result, problem, 'here', changed), problem || changed ? 'warning' : 'success')}
        />
      ) : null}
      {dialog === 'forgive' ? (
        <ForgiveDialog {...dialogProps} requestWaits={approved !== null} onForgiven={(result, changed, held) => saved(result.loan, doneText.forgiven(held, result, changed && 'otherReason'), changed ? 'warning' : 'success')} />
      ) : null}
    </>
  );
}
