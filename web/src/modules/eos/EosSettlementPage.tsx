import { BanIcon, PrinterIcon, RefreshCwIcon, SendIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { FormulasUsed } from './FormulasUsed';
import { AmountsSection } from './adjust/AmountsSection';
import { EntriesSection } from './adjust/EntriesSection';
import { RemarksSection } from './adjust/RemarksSection';
import { TerminationSelect, eosFieldErrors } from './EosCalculatorPage';
import { ExitCasePlan } from '@/modules/tasks/exitPlans/ExitCasePlan';
import { EosCustodySection } from './EosCustodySection';
import { EosExitLinesSection } from './EosExitLinesSection';
import { useMonthLabel } from '@/modules/time/timeUi';
import { eosApi } from './eosApi';
import {
  type CalculatorErrors,
  custodyFormOf,
  exitLinesFormOf,
  exitLinesOf,
  isBothLinesUnconfirmed, isLoanPayoutInPayroll,
  isRulesBelowLaw,
  isConfirmationOutdated,
  isCustodyOutstanding,
  isEditOutdated,
  settlementActions,
  wageRefusal,
} from './eosModel';
import type { Settlement, SettlementDocument, TerminationType } from './eosTypes';
import { PaymentBadge, PaymentSection } from './payment/PaymentSection';
import { SentBack } from './SentBack';
import { AttendanceCard } from './attendance/AttendanceCard';
import { sheetRefusal } from './attendance/attendanceModel';
import { DifferencesSection } from './differences/DifferencesSection';
import { differenceStop, linesOf } from './differences/differencesModel';
import { EarlierMonthsSection } from './months/EarlierMonthsSection';
import { Receipt } from './salary/SalaryLines';
import { SalarySection } from './salary/SalarySection';
import { isPayrollBusy, isStuck, salaryStop, sheetNotCounted } from './salary/salaryModel';
import { leaveStop, openLeavesOf } from './leaves/openLeavesModel';
import { additionsOf, monthStop, paidBy, stoppedByMonth } from './months/monthsModel';
import { EosBreakdown, SettlementStatusBadge, useServiceText } from './eosUi';
import { EOS_PATHS } from './paths';
import { useEosTranslation } from './useEosTranslation';
import { useOwnSettlement } from './useOwnSettlement';
import { useSettlementNow } from './useSettlementNow';

/**
 * `/eos/settlements/<id>` — one settlement: status and actions (recalculate / change terms, send for
 * approval, cancel while DRAFT), then the settlement document laid out for one A4 page (print hides
 * the app shell, the buttons and the warnings). Arabic RTL first. Data: GET …/document.
 */
export function EosSettlementPage({ id }: { id: string }) {
  const client = useApiClient();
  const load = useApiLoad(() => eosApi.document(client, id), [client, id]);
  const now = useSettlementNow(load.state.status === 'ready' ? load.state.data.settlement : null);
  // Nobody prepares, changes or sends his own settlement: what is offered waits until that is known.
  const own = useOwnSettlement(load.state.status === 'ready' ? load.state.data.settlement.employee_id : null);

  if (load.state.status === 'loading' || (load.state.status === 'ready' && own === 'unknown')) return <LoadingState lines={10} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  const doc = load.state.data;
  return (
    <SettlementView
      doc={doc}
      settlement={now.settlement ?? doc.settlement}
      rest={now.rest}
      own={own === 'own'}
      onRead={now.read}
      onChanged={now.changed}
      onReload={() => {
        now.forget();
        load.reload();
      }}
    />
  );
}

function SettlementView({
  doc,
  settlement,
  rest,
  own,
  onRead,
  onChanged,
  onReload,
}: {
  doc: SettlementDocument;
  settlement: Settlement;
  /** What is worked out at reading is known, is being read after a change, or could not be read. */
  rest: 'known' | 'reading' | 'unread';
  /** It is the reader's own, and he is not the account owner. */
  own: boolean;
  /** It was read on its own. */
  onRead: (settlement: Settlement) => void;
  /** It is the answer of a change, which does not say everything: it is read again. */
  onChanged: (settlement: Settlement) => void;
  onReload: () => void;
}) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const dates = useDateFormatters();
  const pick = usePick();
  const serviceText = useServiceText();
  const isNew = new URLSearchParams(useLocationSearch()).get('new') === '1';
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(isNew ? t('detail.saved') : null);
  const [dialog, setDialog] = useState<'terms' | 'cancel' | 'send' | null>(null);
  const [custodyBlocked, setCustodyBlocked] = useState(false);
  const [confirmationOutdated, setConfirmationOutdated] = useState(false);
  const [loanBlocked, setLoanBlocked] = useState(false);
  const [rulesBlocked, setRulesBlocked] = useState(false);
  const [editBlocked, setEditBlocked] = useState(false);
  const [sheetBlocked, setSheetBlocked] = useState<ReturnType<typeof sheetRefusal>>(null);
  const [monthBlocked, setMonthBlocked] = useState(false);
  const [differencesBlocked, setDifferencesBlocked] = useState<ReturnType<typeof differenceStop>>(null);
  const [salaryBlocked, setSalaryBlocked] = useState<ReturnType<typeof salaryStop>>(null);
  const [leaveBlocked, setLeaveBlocked] = useState<'LEAVE_NOT_APPLIED' | 'OPEN_LEAVES_WAITING' | 'recalculate' | null>(null);
  const salaryHeading = useRef<HTMLHeadingElement | null>(null);
  const differencesHeading = useRef<HTMLHeadingElement | null>(null);
  const monthsHeading = useRef<HTMLHeadingElement | null>(null);
  const [wageBlocked, setWageBlocked] = useState<ReturnType<typeof wageRefusal>>(null);
  const custodyHeading = useRef<HTMLHeadingElement | null>(null);
  // The exit lines (T-0152 S2): why sending stopped, a change not saved yet, and what the last save changed.
  const [exitBlocked, setExitBlocked] = useState<'unsaved' | 'bothRefused' | null>(null);
  const [exitDirty, setExitDirty] = useState(false);
  const [exitNotice, setExitNotice] = useState<'savedChanged' | 'notDraft' | null>(null);
  const exitHeading = useRef<HTMLHeadingElement | null>(null);

  const s = settlement;
  const name = pick(doc.employee.full_name_ar, doc.employee.full_name_en) || t('common.unknownEmployee');
  const mayChange = permissions.can(PERMISSION.eosManage) && !own;
  const actions = mayChange ? settlementActions(s.status) : [];
  const editable = s.status === 'DRAFT' && mayChange;
  const draft = s.status !== 'CONFIRMED';

  function jumpTo(target: typeof custodyHeading) {
    const heading = target.current;
    if (!heading) return;
    heading.scrollIntoView?.({ block: 'start', behavior: 'smooth' });
    heading.focus({ preventScroll: true });
  }
  const jumpToCustody = () => jumpTo(custodyHeading);
  const jumpToExitLines = () => jumpTo(exitHeading);

  /** Somebody else sent or cancelled it meanwhile: show it as it stands. */
  async function showAsItStands() {
    const fresh = await callApi(() => eosApi.get(client, s.id));
    if (!fresh.ok) {
      setFailure(fresh.failure);
      return;
    }
    setNotice(null);
    setExitNotice('notDraft');
    onRead(fresh.data);
    requestAnimationFrame(jumpToExitLines);
  }

  /** The last word before it is sent: nothing can be changed while it is being approved. */
  function askToSend() {
    setNotice(null);
    setExitNotice(null);
    if (exitDirty) {
      // What HR ticked is not in the net yet: sending now would leave it out.
      setExitBlocked('unsaved');
      jumpToExitLines();
      return;
    }
    setExitBlocked(null);
    setLeaveBlocked(null);
    // Sending calculates again: with another balance it would send a net amount nobody has seen.
    if (s.warnings.includes('LEAVE_BALANCE_CHANGED')) {
      setLeaveBlocked('recalculate');
      return;
    }
    setDialog('send');
  }

  async function submit() {
    setDialog(null);
    setBusy(true);
    setFailure(null);
    setCustodyBlocked(false);
    setConfirmationOutdated(false);
    setLoanBlocked(false);
    setRulesBlocked(false);
    setWageBlocked(null);
    setSheetBlocked(null);
    setMonthBlocked(false);
    setDifferencesBlocked(null);
    setSalaryBlocked(null);
    setEditBlocked(false);
    setLeaveBlocked(null);
    const outcome = await callApi(() => eosApi.submit(client, s.id));
    if (outcome.ok) {
      setBusy(false);
      onChanged(outcome.data);
      setNotice(t('detail.submitted'));
      return;
    }
    if (isCustodyOutstanding(outcome.failure)) {
      // The server's custody list is the truth: reload it, then take HR to the section.
      const fresh = await callApi(() => eosApi.get(client, s.id));
      setBusy(false);
      if (fresh.ok) onRead(fresh.data);
      setCustodyBlocked(true);
      requestAnimationFrame(jumpToCustody);
      return;
    }
    if (monthStop(outcome.failure)) {
      // Which months are owed is read anew: another one may have come since.
      const fresh = await callApi(() => eosApi.get(client, s.id));
      setBusy(false);
      if (fresh.ok) onRead(fresh.data);
      setMonthBlocked(true);
      requestAnimationFrame(() => jumpTo(monthsHeading));
      return;
    }
    const leave = leaveStop(outcome.failure);
    if (leave) {
      // One came, or was decided, since this page was read.
      const fresh = await callApi(() => eosApi.get(client, s.id));
      setBusy(false);
      if (fresh.ok) onRead(fresh.data);
      setLeaveBlocked(leave);
      return;
    }
    setBusy(false);
    if (isConfirmationOutdated(outcome.failure)) {
      setConfirmationOutdated(true);
      return;
    }
    const wage = wageRefusal(outcome.failure);
    if (wage) {
      setWageBlocked(wage);
      return;
    }
    if (isEditOutdated(outcome.failure)) {
      setEditBlocked(true);
      return;
    }
    const differences = differenceStop(outcome.failure);
    if (differences) {
      setDifferencesBlocked(differences);
      return;
    }
    const salary = salaryStop(outcome.failure);
    if (salary) {
      setSalaryBlocked(salary);
      return;
    }
    if (isRulesBelowLaw(outcome.failure)) {
      setRulesBlocked(true);
      return;
    }
    const sheet = sheetRefusal(outcome.failure);
    if (sheet) {
      setSheetBlocked(sheet);
      return;
    }
    if (isLoanPayoutInPayroll(outcome.failure)) {
      setLoanBlocked(true);
      return;
    }
    if (isBothLinesUnconfirmed(outcome.failure)) {
      setExitBlocked('bothRefused');
      requestAnimationFrame(jumpToExitLines);
      return;
    }
    setFailure(outcome.failure);
  }

  /** It was calculated again: what was said about the old amounts is over. */
  function recalculated(next: Settlement) {
    onChanged(next);
    setExitBlocked(null);
    setExitNotice(null);
    setWageBlocked(null);
    setEditBlocked(false);
    setDifferencesBlocked(null);
    setSalaryBlocked(null);
    setLeaveBlocked(null);
    setConfirmationOutdated(false);
  }

  const byHand = {
    settlement: s,
    rest,
    editable,
    onOpen: () => {
      setNotice(null);
      setExitNotice(null);
    },
    onChange: onRead,
    onDone: (next: Settlement, said: string) => {
      onChanged(next);
      setFailure(null);
      setEditBlocked(false);
      setDifferencesBlocked(null);
      setSalaryBlocked(null);
      setNotice(said);
    },
    onReload,
  };

  return (
    <>
      <div className="mb-4 flex flex-col gap-3 print:hidden">
        <Link href={EOS_PATHS.list} className="text-sm text-primary underline-offset-4 hover:underline">
          {t('detail.back')}
        </Link>
        <div className="flex flex-wrap items-center gap-2">
          <SettlementStatusBadge status={s.status} />
          <PaymentBadge settlement={s} />
          <div className="ms-auto flex flex-wrap gap-2">
            {actions.includes('recalculate') ? (
              <Button type="button" variant="outline" disabled={busy} onClick={() => setDialog('terms')}>
                <RefreshCwIcon aria-hidden="true" />
                {t('detail.recalculate')}
              </Button>
            ) : null}
            {actions.includes('cancel') ? (
              <Button type="button" variant="outline" disabled={busy} onClick={() => setDialog('cancel')}>
                <BanIcon aria-hidden="true" />
                {t('detail.cancel')}
              </Button>
            ) : null}
            <Button type="button" variant="outline" onClick={() => window.print()}>
              <PrinterIcon aria-hidden="true" />
              {t('detail.print')}
            </Button>
            {actions.includes('submit') && openLeavesOf(s).length === 0 ? (
              <Button type="button" disabled={busy} onClick={askToSend}>
                <SendIcon aria-hidden="true" />
                {busy ? t('detail.submitting') : t('detail.submit')}
              </Button>
            ) : null}
          </div>
        </div>
        <Notice text={notice} />
        {rest === 'unread' ? (
          <InlineMessage tone="warning" role="alert">
            {t('detail.unread')}{' '}
            <button type="button" className="inline-flex min-h-11 items-center underline underline-offset-4" onClick={() => onChanged(s)}>
              {t('sentBack.retry')}
            </button>
          </InlineMessage>
        ) : null}
        {failure ? <SaveFailureMessage failure={failure} /> : null}
        {custodyBlocked ? (
          <InlineMessage tone="danger" role="alert">
            <p className="font-medium">{t('custody.outstandingTitle')}</p>
            <p>{t('custody.outstandingBody')}</p>
            <button type="button" className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4" onClick={jumpToCustody}>
              {t('custody.goTo')}
            </button>
          </InlineMessage>
        ) : null}
        {confirmationOutdated ? (
          <InlineMessage tone="danger" role="alert">
            {t('detail.confirmationOutdated')}
          </InlineMessage>
        ) : null}
        {wageBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {t(`detail.wageRefused.${wageBlocked}`)}
          </InlineMessage>
        ) : null}
        {editBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {/* The refusal stored nothing: a draft from before shows the new amount only once it is calculated again. */}
            {t(s.warnings.includes('EDIT_OUTDATED') ? 'adjust.amounts.refused' : 'adjust.amounts.refusedRecalculate')}
          </InlineMessage>
        ) : null}
        {rulesBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {/* A draft from before says which value only once it is calculated again. */}
            {t(s.warnings.includes('RULES_BELOW_LAW') ? 'rulesBelowLaw.refused' : 'rulesBelowLaw.refusedRecalculate')}
          </InlineMessage>
        ) : null}
        {sheetBlocked ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t(`attendance.sending.${sheetBlocked}`)}</p>
            <Link href={EOS_PATHS.attendance(s.id)} className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4">
              {t('attendance.open')}
            </Link>
          </InlineMessage>
        ) : null}
        {monthBlocked ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t('months.notSent')}</p>
            <button type="button" className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4" onClick={() => jumpTo(monthsHeading)}>
              {t('months.goTo')}
            </button>
          </InlineMessage>
        ) : null}
        {differencesBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {/* The refusal stored nothing: which day it is stands on the card only once the draft is calculated again. */}
            <p>{t(`differences.notSent.${differencesBlocked === 'ATTENDANCE_CHOICE_OUTDATED' && linesOf(s).some(({ state }) => state === 'CHANGED') ? 'choose' : differencesBlocked}`)}</p>
            {linesOf(s).length > 0 && differencesBlocked !== 'PAYROLL_BUSY' ? (
              <button type="button" className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4" onClick={() => jumpTo(differencesHeading)}>
                {t('differences.goTo')}
              </button>
            ) : null}
          </InlineMessage>
        ) : null}
        {salaryBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {/* The refusal stored nothing: which month it is stands on the card only once the draft is calculated again. */}
            <p>{t(`salary.notSent.${salaryBlocked === 'SALARY_NOT_CALCULATED' && isStuck(s) ? 'repair' : salaryBlocked}`)}</p>
            <button type="button" className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4" onClick={() => jumpTo(salaryHeading)}>
              {t('salary.goTo')}
            </button>
          </InlineMessage>
        ) : null}
        {leaveBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {t(`openLeaves.notSent.${leaveBlocked}`)}
          </InlineMessage>
        ) : null}
        {loanBlocked ? (
          <InlineMessage tone="danger" role="alert">
            {t('warning.LOAN_PAYOUT_IN_PAYROLL')}
          </InlineMessage>
        ) : null}
        {exitBlocked ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t(`exitLines.${exitBlocked}`)}</p>
            {exitLinesOf(s).shown ? (
              <button type="button" className="mt-1 inline-flex min-h-11 items-center underline underline-offset-4" onClick={jumpToExitLines}>
                {t('exitLines.goTo')}
              </button>
            ) : null}
          </InlineMessage>
        ) : null}
        {exitNotice ? (
          <InlineMessage tone="warning" role="alert">
            {t(`exitLines.${exitNotice}`)}
          </InlineMessage>
        ) : null}
        {s.status === 'DRAFT' && s.warnings.includes('CUSTODY_CHANGED') ? (
          <InlineMessage tone="warning" role="status">
            {t('warning.CUSTODY_CHANGED')}
          </InlineMessage>
        ) : null}
        {/* Sent, or sent and come back: who refused it and in which words (T-0290 W4). */}
        {s.approval_request_id && (s.status === 'DRAFT' || s.status === 'PENDING_APPROVAL') ? (
          <SentBack
            settlement={s}
            requestId={s.approval_request_id}
            approvedText={stoppedByMonth(s) ? t('months.approvedThenOpen') : null}
            otherwise={
              s.status === 'PENDING_APPROVAL' ? (
                <InlineMessage tone="info">
                  {t('detail.waiting')}{' '}
                  <Link href={`/requests/${s.approval_request_id}`} className="underline underline-offset-4">
                    {t('detail.openRequest')}
                  </Link>
                </InlineMessage>
              ) : null
            }
          />
        ) : null}
        {s.status === 'DRAFT' && own && permissions.can(PERMISSION.eosManage) ? <InlineMessage tone="info">{t('adjust.own')}</InlineMessage> : null}
        {s.status === 'DRAFT' && !own ? <InlineMessage tone="info">{t('detail.draftHint')}</InlineMessage> : null}
        {s.status === 'CANCELLED' ? <InlineMessage tone="warning">{t('detail.cancelledHint')}</InlineMessage> : null}
        <PaymentSection
          settlement={s}
          name={name}
          onOpen={() => setNotice(null)}
          onChange={onRead}
          onDone={(next, said) => {
            onChanged(next);
            setFailure(null);
            setNotice(said);
          }}
          onReload={onReload}
        />
        {sheetNotCounted(s) ? (
          <InlineMessage tone="warning" role="status">
            <p>{t('salary.sheetSince.text')}</p>
            {actions.includes('recalculate') ? (
              <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground max-md:h-11" disabled={busy} onClick={() => setDialog('terms')}>
                <RefreshCwIcon aria-hidden="true" />
                {t('salary.sheetSince.recalculate')}
              </Button>
            ) : null}
          </InlineMessage>
        ) : null}
        <AttendanceCard settlement={s} rest={rest} />
        <EarlierMonthsSection
          settlement={s}
          rest={rest}
          mayChange={mayChange}
          headingRef={monthsHeading}
          onOpen={() => {
            setNotice(null);
            setMonthBlocked(false);
          }}
          onChange={onRead}
          onDone={byHand.onDone}
          onReload={onReload}
        />
        {s.status !== 'CANCELLED' ? <SalarySection {...byHand} headingRef={salaryHeading} /> : null}
        {s.status !== 'CANCELLED' ? <DifferencesSection {...byHand} headingRef={differencesHeading} /> : null}
        {/* The exit lines (T-0152 S2): notice debt, notice pay, Art. 77 compensation, confirmed by HR. */}
        {s.status !== 'CANCELLED' && exitLinesOf(s).shown ? (
          <EosExitLinesSection
            // Only what it shows makes it start again: an amount or a remark saved elsewhere on the page keeps what was ticked here.
            key={`exit-${s.id}-${s.status}-${JSON.stringify([exitLinesFormOf(s), exitLinesOf(s), confirmationOutdated])}`}
            settlement={s}
            editable={editable}
            outdated={confirmationOutdated}
            headingRef={exitHeading}
            onDirtyChange={setExitDirty}
            onNotDraft={showAsItStands}
            onSaved={(next, changed) => {
              onChanged(next);
              setExitBlocked(null);
              setFailure(null);
              setNotice(changed ? null : t('exitLines.saved'));
              setExitNotice(changed ? 'savedChanged' : null);
              requestAnimationFrame(jumpToExitLines);
            }}
          />
        ) : null}
        {/* Un-returned custody (T-0125): charged or waived before the settlement can be sent. */}
        {s.status !== 'CANCELLED' ? (
          <EosCustodySection
            key={`${s.id}-${s.status}-${JSON.stringify([custodyFormOf(s), s.custody])}`}
            settlement={s}
            editable={editable}
            headingRef={custodyHeading}
            onSaved={(next) => {
              onChanged(next);
              setCustodyBlocked(false);
              setFailure(null);
              setNotice(t('custody.saved'));
            }}
          />
        ) : null}
        {/* What HR does by hand (T-0290 S-G): other amounts, additions, deductions, remarks. */}
        {s.status !== 'CANCELLED' ? (
          <>
            <AmountsSection {...byHand} onRecalculated={recalculated} />
            <FormulasUsed settlement={s} />
            <EntriesSection {...byHand} />
            <RemarksSection {...byHand} />
          </>
        ) : null}
      </div>

      {draft ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('detail.provisional')}
        </InlineMessage>
      ) : null}

      <article
        aria-labelledby="eos-title"
        className="mx-auto flex max-w-3xl flex-col gap-6 rounded-card border border-border bg-card p-6 print:max-w-none print:border-0 print:p-0"
      >
        <header className="flex flex-wrap items-start justify-between gap-4 border-b border-border pb-4">
          <div>
            <p className="text-sm text-muted-foreground">{pick(doc.legal_entity.name_ar, doc.legal_entity.name_en)}</p>
            <h1 id="eos-title" className="text-xl font-semibold">
              {t('doc.title')}
            </h1>
          </div>
          <dl className="text-sm">
            <div className="flex gap-2">
              <dt className="text-muted-foreground">{t('doc.ref')}</dt>
              <dd>
                <bdi dir="ltr" className="font-mono">{s.id.slice(-8).toUpperCase()}</bdi>
              </dd>
            </div>
            <div className="flex gap-2">
              <dt className="text-muted-foreground">{t('doc.date')}</dt>
              <dd>{dates.civil(doc.generated_on)}</dd>
            </div>
          </dl>
        </header>

        <dl className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-3">
          <div>
            <dt className="text-muted-foreground">{t('doc.employee')}</dt>
            <dd className="font-medium">{name}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('doc.code')}</dt>
            <dd className="font-medium">
              <bdi dir="ltr" className="font-mono">{doc.employee.employee_code}</bdi>
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('doc.service')}</dt>
            <dd className="font-medium">{serviceText(s.service)}</dd>
          </div>
        </dl>

        <EosBreakdown settlement={s} hireDate={doc.employee.hire_date} />

        {s.note ? (
          <p className="text-sm">
            <span className="text-muted-foreground">{t('doc.note')}: </span>
            {s.note}
          </p>
        ) : null}

        <section aria-labelledby="eos-ack" className="break-inside-avoid text-sm">
          <h2 id="eos-ack" className="mb-2 text-base font-semibold">{t('doc.ackTitle')}</h2>
          <Receipt settlement={s} name={name} />
          <div className="mt-8 grid grid-cols-3 gap-6">
            {(['employee', 'hr', 'finance'] as const).map((who) => (
              <div key={who} className="flex flex-col gap-8">
                <span className="font-medium">{t(`doc.sign.${who}`)}</span>
                <span className="border-t border-border pt-1 text-xs text-muted-foreground">{t('doc.signature')}</span>
              </div>
            ))}
          </div>
        </section>

        <footer className="border-t border-border pt-3 text-xs text-muted-foreground">
          {/* An amount somebody set is not what the law and the rules give (q1092-1). */}
          {t(s.award_edit || s.leave_edit ? 'doc.footerSet' : 'doc.footer', { date: dates.civil(s.rules_effective_from) })}
        </footer>
      </article>

      {/* The exit plan that ran for the case of this settlement, and its tasks (T-0258 S1). */}
      <ExitCasePlan settlementId={s.id} employeeId={s.employee_id} />

      {dialog === 'terms' ? (
        <TermsDialog
          settlement={s}
          onClose={() => setDialog(null)}
          onDone={(next) => {
            recalculated(next);
            setDialog(null);
            setNotice(t('detail.recalculated'));
            // The new amounts are confirmed next: take HR there.
            if (confirmationOutdated) requestAnimationFrame(jumpToExitLines);
          }}
        />
      ) : null}
      {dialog === 'send' ? (
        <FormDialog
          title={t('detail.sendTitle')}
          description={t('detail.sendHint')}
          saving={false}
          failure={null}
          hasErrors={false}
          onClose={() => setDialog(null)}
          onSubmit={() => {
            void submit();
            return false;
          }}
          submitLabel={t('detail.sendConfirm')}
        />
      ) : null}
      {dialog === 'cancel' ? (
        <CancelDialog
          settlement={s}
          rest={rest}
          onClose={() => setDialog(null)}
          onDone={(next) => {
            onChanged(next);
            setDialog(null);
            setNotice(t('detail.cancelled'));
          }}
        />
      ) : null}
    </>
  );
}

/**
 * Recalculate with today's data; the reason and the last working day can change too, except on a settlement of an exit
 * case: there the case holds them (the server refuses with TERMS_FROM_EXIT_CASE).
 */
function TermsDialog({ settlement, onClose, onDone }: { settlement: Settlement; onClose: () => void; onDone: (s: Settlement) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [type, setType] = useState<TerminationType>(settlement.termination_type);
  const [day, setDay] = useState(settlement.last_working_day);
  const [errors, setErrors] = useState<CalculatorErrors>({});
  /** Payroll works on a run of his. */
  const [busy, setBusy] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) {
      setErrors({ last_working_day: 'form.required' });
      return true;
    }
    setErrors({});
    setSaving(true);
    setFailure(null);
    setBusy(false);
    const body = {
      ...(type !== settlement.termination_type ? { termination_type: type } : {}),
      ...(day !== settlement.last_working_day ? { last_working_day: day } : {}),
    };
    const outcome = await callApi(() => eosApi.recalculate(client, settlement.id, body));
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const fields = eosFieldErrors(outcome.failure.details);
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    if (isPayrollBusy(outcome.failure)) setBusy(true);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('terms.title')}
      description={settlement.exit ? t('terms.exitHint') : t('terms.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('terms.submit')}
    >
      {busy ? (
        <InlineMessage tone="warning" role="alert">
          {t('salary.busy')}
        </InlineMessage>
      ) : null}
      {settlement.exit ? null : (
        <>
          <Field label={t('calc.type')} required error={errors.termination_type ? t(errors.termination_type) : undefined}>
            {(control) => <TerminationSelect control={control} value={type} onChange={setType} />}
          </Field>
          <Field label={t('calc.endDate')} required error={errors.last_working_day ? t(errors.last_working_day) : undefined}>
            {(control) => <Input {...control} type="date" name="last_working_day" value={day} onChange={(event) => setDay(event.target.value)} />}
          </Field>
        </>
      )}
    </FormDialog>
  );
}

function CancelDialog({ settlement, rest, onClose, onDone }: { settlement: Settlement; rest: 'known' | 'reading' | 'unread'; onClose: () => void; onDone: (s: Settlement) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const month = useMonthLabel();
  const months = paidBy(settlement);
  const unknown = months.length === 0 && rest !== 'known' && additionsOf(settlement).length > 0;

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => eosApi.cancel(client, settlement.id));
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('detail.cancelTitle')}
      description={`${t('detail.cancelHint')} ${t(settlement.exit ? 'detail.cancelExit' : 'detail.cancelPerson')}${months.length > 0 ? ` ${t('months.opensAgain', { months: months.map(month).join(t('months.and')) })}` : ''}${unknown ? ` ${t('months.maybeCancel')}` : ''}`}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('detail.cancelConfirm')}
      submitVariant="destructive"
    />
  );
}
