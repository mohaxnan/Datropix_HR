import { ExternalLinkIcon } from 'lucide-react';
import { type ReactNode, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { useSentence } from '@/modules/loans/LoanTimeline';
import type { Loan } from '@/modules/loans/loanTypes';
import { loansApi } from '@/modules/loans/loansApi';
import { refusalKey, scheduleStart, startsAfterRun } from '@/modules/loans/loansModel';
import { LOANS_PATHS } from '@/modules/loans/paths';
import { useLoanTypeName } from '@/modules/loans/useLoanTypeName';
import { useLoansTranslation } from '@/modules/loans/useLoansTranslation';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isOpenRun } from '../../entryMonth';
import type { PayrollRun } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { RiyalText } from '../../RiyalText';
import { type Unread, useUnread } from '../../unread';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type Fact, FactRows, SideDrawer } from '../SideDrawer';
import { type LoanChange, type Staged, applyAll, lastMonth, planOf, withChange, withoutChange } from './loanPlan';
import { LoanSchedule, useChangeText, useRefusalText } from './LoanSchedule';
import { OriginalRequest } from './OriginalRequest';
import { type SaveResult, saveChanges } from './saveLoan';

/** A change without its own id yet. */
export type FirstChange = { kind: 'skip'; month: string; row: string } | { kind: 'undo'; month: string; skipId: string };

/** What came out of the last try to save, as long as it is not everything. */
interface Partly {
  saved: LoanChange[];
  /** Not saved; `kept` = still waiting on the page, to save again or to take away. */
  rest: LoanChange[];
  kept: boolean;
  why: string;
  /** The same for the page, when the drawer has closed by itself: there no schedule stands under it. */
  whyOnPage: string;
  /** No answer came, and the loan could not be read since: whether this one was saved is not known. */
  doubt?: LoanChange;
  /** The loan is not there any more, or not for this reader: nobody is sent to its page. */
  gone?: boolean;
}

const REASON_MAX = 300;
const newId = () => `new-${crypto.randomUUID?.() ?? Math.random().toString(36).slice(2)}`;

/**
 * One loan (T-0279 S2): what it is, who asked for it and its papers, and its schedule across the years. While the run is open its
 * coming months are skipped, taken back or given another amount: all of it is shown as it will be, and saved together.
 */
export function LoanDetails({
  loan,
  run,
  whose,
  name,
  own,
  editable,
  firstTab,
  first,
  onLoan,
  onSaved,
  onClose,
}: {
  loan: Loan;
  run: PayrollRun;
  whose: ReactNode;
  /** His name, for what is said about him outside the drawer. */
  name: string;
  own: boolean;
  /** False once the run is sent, for a closed loan, for one's own, and without the right: then it is only read. */
  editable: boolean;
  firstTab: 'info' | 'schedule';
  first: FirstChange | null;
  /** The loan as the server has it now. */
  onLoan: (loan: Loan) => void;
  /** Something was saved (its message), or the run may have moved on (null): the page reads the run again. */
  onSaved: (message: string | null) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const refusalText = useRefusalText();
  const whyText = useWhy();
  const ids = useId();
  const [tab, setTab] = useState(firstTab);
  const stored = planOf(loan);
  const [start] = useState<Staged>(() => (first && editable ? withChange(stored, [], { ...first, id: newId() }) : { ok: true, changes: [] }));
  const [waiting, setWaiting] = useState<LoanChange[]>(start.ok ? start.changes : []);
  /** Why the last choice was not taken over. */
  const [refused, setRefused] = useState<string | null>(start.ok ? null : refusalText(start.code));
  const [reason, setReason] = useState('');
  const [saving, setSaving] = useState(false);
  const [partly, setPartly] = useState<Partly | null>(null);
  /** The loan could not be read again after a lost answer. */
  const [readFailed, setReadFailed] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [revision, setRevision] = useState(0);
  const resultRef = useRef<HTMLDivElement>(null);
  // The run was sent while changes were waiting: nothing is saved any more, and that is said.
  const changes = editable ? waiting : [];
  const lost = editable ? [] : waiting;
  const next = applyAll(stored, changes);
  const plan = next.ok ? next.plan : stored;
  const tooLong = [...reason.trim()].length > REASON_MAX;

  /** For the page, if the run is read again without this person and the drawer closes by itself (q974-13). */
  const forPage = (message: Partly): Unread => ({
    // Only when nothing else is left is it unknown whether everything was saved.
    title: t(message.doubt && message.rest.length === 0 ? 'unread.loan.doubt' : 'unread.loan.title', { name }),
    body: (
      <>
        <p>{message.whyOnPage}</p>
        <Lists {...message} />
        <p>{t(message.gone ? 'unread.loan.nextGone' : 'unread.loan.next')}</p>
        {message.gone ? null : (
          <Button asChild variant="outline" size="sm" className="w-fit max-md:h-11">
            <Link href={LOANS_PATHS.loan(loan.id)}>
              {t('unread.loan.open')}
              <ExternalLinkIcon aria-hidden="true" />
            </Link>
          </Button>
        )}
      </>
    ),
  });
  const notSaved = (rest: LoanChange[], why: string): Partly => ({ saved: [], rest, kept: false, why, whyOnPage: why });
  const unread = useUnread(
    saving ? null : partly ? forPage(partly) : lost.length > 0 ? forPage(notSaved(lost, t('runLoans.closedMeanwhile'))) : changes.length > 0 ? forPage(notSaved(changes, t('unread.loan.moved'))) : null,
  );
  const close = () => {
    unread.read();
    onClose();
  };

  function take(result: Staged) {
    setRefused(result.ok ? null : refusalText(result.code));
    if (!result.ok) return;
    setWaiting(result.changes);
    setPartly(null);
  }

  async function save() {
    if (tooLong) return;
    setSaving(true);
    setRefused(null);
    setPartly(null);
    const result = await saveChanges(client, loan, changes, reason);
    setSaving(false);
    setRevision((n) => n + 1);
    onLoan(result.loan);
    if (!result.stop) {
      setWaiting([]);
      setReason('');
      onSaved(t('runLoans.saved'));
      return;
    }
    // After somebody else's change nobody is asked to save again what he chose on the old schedule.
    const kept = !['stale', 'unknown', 'gone'].includes(result.stop.reason) && applyAll(planOf(result.loan), result.rest).ok;
    setWaiting(kept ? result.rest : []);
    const doubt = result.stop.reason === 'unknown' ? result.rest[0] : undefined;
    const message: Partly = { saved: result.saved, rest: doubt ? result.rest.slice(1) : result.rest, kept, ...whyText(result), doubt, gone: result.stop.reason === 'gone' };
    setPartly(message);
    setReadFailed(null);
    unread.late(forPage(message));
    onSaved(null);
    requestAnimationFrame(() => resultRef.current?.focus());
  }

  /** After a lost answer: nothing is chosen on a schedule that may be another one by now. */
  async function readAgain() {
    setSaving(true);
    setReadFailed(null);
    const fresh = await callApi(() => loansApi.get(client, loan.id));
    setSaving(false);
    if (!fresh.ok) {
      const gone = fresh.failure.code === 'NOT_FOUND';
      if (gone) setPartly((prev) => prev && { ...prev, gone });
      return setReadFailed(t(gone ? 'runLoans.readAgainGone' : 'runLoans.readAgainFailed'));
    }
    onLoan(fresh.data);
    onSaved(null);
    setRevision((n) => n + 1);
    setPartly(null);
  }

  const tabs = ['info', 'schedule'] as const;
  return (
    <SideDrawer
      title={t(editable ? 'runLoans.edit' : 'runLoans.details')}
      back
      locked={saving}
      onClose={() => (changes.length > 0 ? setLeaving(true) : close())}
      action={
        changes.length > 0 ? (
          <Button type="button" className="ms-auto max-md:h-11" disabled={saving || tooLong} onClick={() => void save()}>
            {saving ? t('drawer.saving') : t('runLoans.save', { count: changes.length })}
          </Button>
        ) : undefined
      }
    >
      {whose}
      <div role="tablist" aria-label={t('runLoans.tabs')} className="grid grid-cols-2 border-b border-border">
        {tabs.map((key) => (
          <button
            key={key}
            id={`${ids}-${key}`}
            type="button"
            role="tab"
            aria-selected={tab === key}
            aria-controls={`${ids}-panel`}
            tabIndex={tab === key ? 0 : -1}
            className={cn('-mb-px min-h-11 cursor-pointer border-b-2 border-transparent text-sm text-muted-foreground aria-selected:border-foreground aria-selected:font-semibold aria-selected:text-foreground', focusRingClasses)}
            onClick={() => setTab(key)}
            onKeyDown={(event) => {
              if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
              const other = key === 'info' ? 'schedule' : 'info';
              setTab(other);
              document.getElementById(`${ids}-${other}`)?.focus();
            }}
          >
            {t(`runLoans.tab.${key}`)}
          </button>
        ))}
      </div>
      <div id={`${ids}-panel`} role="tabpanel" aria-labelledby={`${ids}-${tab}`} className="flex flex-col gap-4">
        <div ref={resultRef} tabIndex={-1} className="flex flex-col gap-3 outline-none empty:hidden">
          {partly ? <NotAllSaved {...partly} closed={!isOpenRun(run)} readFailed={readFailed} onReadAgain={saving ? null : () => void readAgain()} /> : null}
          {lost.length > 0 && !partly ? <NotAllSaved {...notSaved(lost, t('runLoans.closedMeanwhile'))} closed readFailed={null} onReadAgain={null} /> : null}
        </div>
        {run.needs_recalculation && (editable || partly !== null) ? <InlineMessage tone="warning">{t('runLoans.outdated')}</InlineMessage> : null}
        {startsAfterRun(loan, payingMonth(loan, run)) ? <InlineMessage>{t(payingMonth(loan, run) ? 'runLoans.info.startsAfter' : 'runLoans.info.mayMove')}</InlineMessage> : null}
        {tab === 'info' ? (
          <Info loan={loan} run={run} own={own} />
        ) : (
          <>
            <LoanSchedule
              loan={loan}
              run={run}
              plan={plan}
              changes={changes}
              editable={editable && !saving && !partly?.doubt}
              reason={reason}
              reasonError={tooLong ? t('runLoans.reasonLong') : undefined}
              onReason={setReason}
              refused={refused}
              onChange={(change) => take(withChange(stored, changes, { ...change, id: newId() }))}
              onTry={(change) => withChange(stored, changes, { ...change, id: 'try' })}
              onRemove={(id) => take(withoutChange(stored, changes, id))}
              onClear={() => {
                setWaiting([]);
                setReason('');
                setRefused(null);
                setPartly(null);
              }}
            />
            <History loanId={loan.id} own={own} revision={revision} />
          </>
        )}
      </div>
      {leaving ? (
        <FormDialog
          title={t('runLoans.leave.title')}
          description={t('runLoans.leave.text', { count: changes.length })}
          saving={false}
          failure={null}
          hasErrors={false}
          dismissLabel={t('runLoans.leave.stay')}
          submitLabel={t('runLoans.leave.go')}
          submitVariant="destructive"
          onClose={() => setLeaving(false)}
          onSubmit={() => {
            setLeaving(false);
            close();
            return false;
          }}
        />
      ) : null}
    </SideDrawer>
  );
}

/** Why the saving stopped, in words; after somebody else's change also who that was. */
function useWhy() {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const pick = usePick();
  const both = (why: string, whyOnPage = why) => ({ why, whyOnPage });
  return ({ loan, stop }: SaveResult): Pick<Partly, 'why' | 'whyOnPage'> => {
    if (!stop) return both('');
    if (stop.reason === 'stale') {
      const by = loan.last_month_change?.by;
      const name = by && pick(by.full_name_ar, by.full_name_en);
      return name ? both(t('runLoans.why.staleBy', { name }), t('unread.loan.staleBy', { name })) : both(t('runLoans.why.stale'), t('unread.loan.stale'));
    }
    if (stop.reason === 'unknown') return both(t('runLoans.why.unknown'), t('unread.loan.unknown'));
    if (stop.reason === 'gone') return both(t('runLoans.why.gone'));
    const key = refusalKey(stop.failure);
    // Of a loan being repaid: it is not cancelled for this, as one that waits for its payout is.
    if (key === 'refused.CONSENT_REFUSED') return both(t('runLoans.why.consentRefused'));
    if (key) return both(tLoans(key));
    return both(t(stop.failure.kind === 'denied' ? 'runLoans.why.denied' : stop.failure.kind === 'unauthenticated' ? 'runLoans.why.signedOut' : 'runLoans.why.failed'));
  };
}

/** Exactly what was saved and what was not. */
function Lists({ saved, rest, doubt }: Pick<Partly, 'saved' | 'rest' | 'doubt'>) {
  const { t } = usePayrollTranslation();
  const describe = useChangeText();
  const list = (title: string, changes: LoanChange[]) =>
    changes.length > 0 ? (
      <div>
        <p className="font-semibold">{title}</p>
        <ul className="list-disc ps-5">
          {changes.map((change) => (
            <li key={change.id}>
              <RiyalText>{describe(change)}</RiyalText>
            </li>
          ))}
        </ul>
      </div>
    ) : null;
  return (
    <>
      {list(t('runLoans.savedList'), saved)}
      {doubt ? list(t('runLoans.doubtList'), [doubt]) : null}
      {list(t('runLoans.notSavedList'), rest)}
    </>
  );
}

function NotAllSaved({ kept, closed, why, doubt, readFailed, onReadAgain, saved, rest }: Partly & { /** The run was sent or locked meanwhile: nothing more is saved from here. */ closed: boolean; readFailed: string | null; onReadAgain: (() => void) | null }) {
  const { t } = usePayrollTranslation();
  return (
    <InlineMessage tone="danger" role="alert">
      <div className="flex flex-col gap-2">
        <p>{why}</p>
        <Lists saved={saved} rest={rest} doubt={doubt} />
        {kept ? <p>{t(closed ? 'runLoans.keptClosed' : 'runLoans.keptHint')}</p> : null}
        {doubt ? (
          <Button type="button" size="sm" variant="outline" className="w-fit max-md:h-11" disabled={onReadAgain === null} onClick={() => onReadAgain?.()}>
            {t('runLoans.readAgain')}
          </Button>
        ) : null}
        {readFailed ? <p className="font-semibold">{readFailed}</p> : null}
      </div>
    </InlineMessage>
  );
}

/** The month of this run when it is the one that pays the loan out. */
const payingMonth = (loan: Loan, run: Pick<PayrollRun, 'id' | 'month'>) => (loan.payout_run_id === run.id ? run.month : null);

/** The loan as it is: nothing here is changed from the run. */
function Info({ loan, run, own }: { loan: Loan; run: Pick<PayrollRun, 'id' | 'month'>; own: boolean }) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const heading = useId();
  const next = loan.next_installment;
  const last = lastMonth(planOf(loan));
  // A schedule that starts no later than this run is not said: the run that pays the loan moves it.
  const paying = payingMonth(loan, run);
  const moves = startsAfterRun(loan, paying) && scheduleStart(loan) <= run.month;
  const facts: Fact[] = [
    { label: t('runLoans.kind'), value: typeName(loan) },
    { label: t('runLoans.info.status'), value: tLoans(`stage.${loan.stage}`) },
    { label: t('runLoans.info.amount'), value: <Sar halalas={loan.principal} unit /> },
    ...(loan.payout_way ? [{ label: t('runLoans.info.way'), value: tLoans(`payout.way.${loan.payout_way}`) }] : []),
    { label: t('runLoans.info.repaid'), value: <Sar halalas={loan.repaid} unit /> },
    { label: t('runLoans.left'), value: <Sar halalas={loan.outstanding} unit /> },
    ...(next
      ? [
          {
            label: t('runLoans.info.next'),
            value: (
              <>
                <Sar halalas={next.amount} unit />{moves ? null : <> · {monthLabel(next.due_month)}</>}
              </>
            ),
          },
        ]
      : []),
    { label: t('runLoans.info.first'), value: !moves ? monthLabel(scheduleStart(loan)) : paying ? t('runLoans.info.afterMonth', { month: monthLabel(paying) }) : t('runLoans.info.afterRun') },
    ...(last && !moves ? [{ label: t('runLoans.info.last'), value: monthLabel(last) }] : []),
  ];
  return (
    <>
      <FactRows facts={facts} />
      {loan.note ? (
        <div className="text-sm">
          <p id={`${heading}-note`}>{t('runLoans.info.note')}</p>
          <p aria-labelledby={`${heading}-note`} className="mt-1.5 rounded-input border border-border bg-muted px-3.5 py-3 wrap-anywhere">
            {loan.note}
          </p>
        </div>
      ) : null}
      <section aria-labelledby={heading}>
        <h3 id={heading} className="mb-2.5 font-semibold">
          {t('runLoans.request.title')}
        </h3>
        <OriginalRequest loan={loan} own={own} />
      </section>
      <Button asChild variant="outline" className="max-md:h-11">
        <Link href={LOANS_PATHS.loan(loan.id)}>
          {t('record.page')}
          <ExternalLinkIcon aria-hidden="true" />
        </Link>
      </Button>
    </>
  );
}

/** The server names who did these; without a name it was a user who has no employee record (or it is the reader's own loan). */
const NAMES_ACTOR: ReadonlySet<string> = new Set(['MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED']);

/** What happened to the loan, when, and who changed a month; the newest first. */
function History({ loanId, own, revision }: { loanId: string; own: boolean; revision: number }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const sentence = useSentence();
  const monthLabel = useMonthLabel();
  const pick = usePick();
  const heading = useId();
  const { state, reload } = useApiLoad(() => loansApi.timeline(client, loanId), [client, loanId, revision]);
  return (
    <section aria-labelledby={heading}>
      <h3 id={heading} className="font-semibold">
        {t('runLoans.history')}
      </h3>
      {state.status === 'loading' ? <LoadingState lines={2} label={t('trail.loading')} /> : null}
      {state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert" className="mt-2">
          <p>{t('runLoans.historyFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={reload}>
            {t('trail.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {state.status === 'ready' ? (
        <ol className="mt-2.5 flex flex-col gap-3.5 border-s-2 border-border ps-4 text-sm">
          {[...state.data.items].reverse().map((entry, index) => (
            <li key={index}>
              {entry.actor ? (
                <p className="font-semibold wrap-anywhere">{pick(entry.actor.full_name_ar, entry.actor.full_name_en)}</p>
              ) : !own && NAMES_ACTOR.has(entry.kind) ? (
                <p className="font-semibold">{t('runLoans.noEmployee')}</p>
              ) : null}
              <p className="text-muted-foreground">{dates.instant(entry.at)}</p>
              <p className="wrap-anywhere">
                {entry.kind === 'POSTPONED' && entry.month && entry.to_month ? t('runLoans.moved', { month: monthLabel(entry.month), to: monthLabel(entry.to_month) }) : <RiyalText>{sentence(entry)}</RiyalText>}
              </p>
              {entry.reason ? <p className="wrap-anywhere text-muted-foreground">{t('runLoans.because', { reason: entry.reason })}</p> : null}
            </li>
          ))}
        </ol>
      ) : null}
    </section>
  );
}
