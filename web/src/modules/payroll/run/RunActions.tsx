import {
  ArrowLeftIcon,
  CalculatorIcon,
  CalendarOffIcon,
  ClipboardListIcon,
  CornerUpLeftIcon,
  DownloadIcon,
  EllipsisVerticalIcon,
  FileSpreadsheetIcon,
  InboxIcon,
  LockOpenIcon,
  type LucideIcon,
  Trash2Icon,
} from 'lucide-react';
import { Fragment, type ReactNode, Suspense, lazy, useEffect, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { Decision } from '@/modules/approvals/approvalsTypes';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { REPORT_PATHS } from '@/modules/reports/paths';
import { filtersQuery } from '@/modules/reports/reportsModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { DeleteRunDialog, isDeletable, rememberDeleted, wasSent } from '../DeleteRun';
import { isOpenRun } from '../entryMonth';
import { type LateChanges, type LatePerson, calculatedSince, isRunBusy, latePeopleOf, lockRefusalOf } from '../lateChanges';
import { LateChangesLine, RunBusy } from '../LateChangesPanel';
import { moneyWarnings } from '../MoneyWarnings';
import { PaidTwiceDialog } from '../PaidTwiceDialog';
import { PAYROLL_PATHS, RUN_ASKS } from '../paths';
import { isNobodyToPay } from '../payGroups/PayGroupUi';
import { payrollApi } from '../payrollApi';
import { actionsFor, mustRecalculate } from '../payrollModel';
import type { PayrollRun, RunAttendance } from '../payrollTypes';
import { ReturnLine, type RunRequest, type RunReturn } from '../ReturnedRun';
import { type LoadedRunAttendance, isAccepted, readRepeats, sheetRefusalOf, twiceRefusalOf, unpaidMonthOf } from '../runAttendance';
import { SheetLinks } from '../RunAttendanceBlock';
import { CalculateFailure } from '../RunTableEntries';
import { isOverHalfAtLock, isSendingStopped } from '../sending/sendingModel';
import { AllowedByCourt } from '../sending/AllowedByCourt';
import type { LoadedStops } from '../sending/SendingStops';
import { maySkip } from '../skip/skipModel';
import { isTrial, trialRefusalOf } from '../trial/trialModel';
import { TrialRefusalMessage } from '../trial/TrialUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { PaidDoubt, WhichRun, paidFacts } from './PaidFacts';
import type { PaidFigures } from './paidFigures';
import { readPayslips } from './payslips';
import type { RunData } from './runData';
import { useRunFiles } from './runFiles';
import { LineButton, RunLine } from './RunLine';
import { DrawerForm, FactRows } from './SideDrawer';
import { useRunDirectory } from './runDirectory';
import { UnconfirmedDialog } from './UnconfirmedDialog';
import { useDecision } from './useDecision';
import { useGroupRights, useRunRights } from '../groupRights';

/** Only for whom a sent run waits for: its own chunk. */
const RunDecision = lazy(() => import('./RunDecision').then((module) => ({ default: module.RunDecision })));
/** Only for a locked run and its right (T-0244 S2): its own chunk. */
const ReopenRunDialog = lazy(() => import('../reopen/ReopenRunDialog').then((module) => ({ default: module.ReopenRunDialog })));
/** Only for an open run never sent (T-0244 S5): its own chunk. */
const SkipRunDialog = lazy(() => import('../skip/SkipRunDialog').then((module) => ({ default: module.SkipRunDialog })));

/** Another place or panel of the page, offered in the ⋮ menu. */
export interface PageItem {
  key: string;
  icon: LucideIcon;
  label: string;
  onSelect: () => void;
}

/**
 * What can be done with the run (T-0278 S2): one main button for its next step, everything else in the ⋮ menu, both
 * handed to `header`; under the head one thin line for each thing that stands in the way, and the dialogs. Every right and every
 * refusal is the server's; a button is only offered when the reader may press it.
 */
export function RunActions({
  header,
  run,
  entityName,
  returned,
  request,
  pageItems,
  lines,
  sendNotes,
  payslips,
  paid,
  onPaidAgain,
  onPayslipsAgain,
  late,
  onLateDetails,
  onReturnDetails,
  onRefused,
  attendance,
  stops,
  onReviewEntries,
  calculating,
  calculateHere,
  outdated,
  possibly,
  calculateFailure,
  onCalculate,
  onChanged,
  onBankFile,
}: {
  /** The head of the page around the buttons made here. */
  header: (actions: { main: ReactNode; menu: ReactNode }) => ReactNode;
  run: PayrollRun;
  /** Whose run it is. */
  entityName: string;
  returned: RunReturn;
  /** What the run was sent with: whether it waits for the reader. */
  request: RunRequest;
  pageItems: readonly PageItem[];
  /** What else stands in the way: shown with the lines made here. */
  lines: ReactNode;
  /** What to know before sending, for the dialog that asks. */
  sendNotes: ReactNode;
  /** Of the calculation the run has now. */
  payslips: RunData['payslipsNow'];
  /** Whom the run pays and how much. */
  paid: PaidFigures;
  onPaidAgain: () => void;
  onPayslipsAgain: () => void;
  /** The pay changed after the calculation: who, why and, once calculated again, by how much. */
  late: LateChanges | null;
  onLateDetails: () => void;
  onReturnDetails: () => void;
  /** `calculatedAt` = the calculation that was refused; the page may have shown an older one. */
  onRefused: (at: 'send' | 'lock', people: LatePerson[], calculatedAt: string | null, sheet?: boolean) => void;
  attendance: LoadedRunAttendance;
  /** Who does not let the run be sent (T-0229). */
  stops: LoadedStops;
  /** Leads to the entries of the month. */
  onReviewEntries: () => void;
  calculating: boolean;
  /** False while the refusal has the button. */
  calculateHere: boolean;
  /** The figures are older than the last change: calculating takes the place of sending (T-0230). */
  outdated: boolean;
  /** They may be older: sending and calculating stand side by side, and the server checks the pay when it is sent (T-0290). */
  possibly: boolean;
  calculateFailure: ApiFailure | null;
  /** `accepted` = the mark of those who are paid without attendance (T-0288). */
  onCalculate: (accepted?: string) => Promise<'done' | 'changed' | 'failed'>;
  onChanged: (next: PayrollRun, message: string | null) => void;
  /** Asks for the bank file (WPS). */
  onBankFile: () => void;
}) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  // Returned, but the run did not open by itself: calculating opens it (T-0185).
  const stuck = run.status === 'REVIEWED' && returned.kind === 'returned';
  const actions: ReturnType<typeof actionsFor> = stuck ? ['calculate'] : actionsFor(run.status);
  const [waiting, setBusy] = useState<string | null>(null);
  const busy = calculating ? 'calculate' : waiting;
  const [confirmLock, setConfirmLock] = useState(false);
  const [lockFailure, setLockFailure] = useState<ApiFailure | null>(null);
  const [confirmSend, setConfirmSend] = useState(false);
  const [sendFailure, setSendFailure] = useState<ApiFailure | null>(null);
  const [deciding, setDeciding] = useState<Decision | null>(null);
  const decision = useDecision(run, { onRun: (now) => onChanged(now, null), onRequest: request.reload });
  const linesRef = useRef<HTMLDivElement>(null);
  const [deleting, setDeleting] = useState(false);
  const [reopening, setReopening] = useState(false);
  const [skipping, setSkipping] = useState(false);
  /** Counts "send for approval" refused because entries changed (T-0168): each refusal takes the focus (T-0184). */
  const [sendRefusal, setSendRefused] = useState<{ count: number; calculatedAt: string | null } | null>(null);
  /** The main button: the focus goes back to it when a question about sending is closed. */
  const mainRef = useRef<HTMLButtonElement>(null);
  /** What the ⋮ menu was asked to open. */
  const next = useRef<(() => void) | null>(null);
  /** The same for a sheet that is not confirmed (T-0149). */
  const [sheetRefused, setSheetRefused] = useState(0);
  /** Something may be paid twice; the number = how often the accepted list was another one by then. */
  const [twice, setTwice] = useState<number | null>(null);
  /** The attendance of some is not confirmed: who, before the run is sent without it; the number = how often they were others by then. */
  const [without, setWithout] = useState<number | null>(null);
  /** The mark of those the run was calculated for without attendance: it goes with the run. */
  const accepted = useRef<string | undefined>(undefined);
  /** The figures to send could not be read again; the number = how often. */
  const [notRead, setNotRead] = useState(0);
  /** An earlier month has a confirmed sheet and no run: it comes first. */
  const [unpaidMonth, setUnpaidMonth] = useState<{ month: string; calculatedAt: string | null; count: number } | null>(null);
  const monthLabel = useMonthLabel();

  // Calculated again: the refusal is about the old numbers.
  const sendRefused = sendRefusal && !calculatedSince(run, sendRefusal.calculatedAt) ? sendRefusal.count : 0;

  const known = attendance.state.status === 'ready' ? attendance.state.data : null;
  const sheetState = known?.state;
  // The sheet is not open any more: if it is opened again, nothing was refused for it yet.
  useEffect(() => {
    if (sheetState && sheetState !== 'OPEN') setSheetRefused(0);
  }, [sheetState]);
  const refusedLate = late?.step === 'refused' ? late : null;
  /** Refused, and the sheet is open: calculating again comes after confirming it. */
  const waitsForSheet = known ? known.state === 'OPEN' && (sheetRefused > 0 || refusedLate?.sheet === true) : sheetRefused > 0;

  /** The numbers were calculated from another sheet, or from another place. */
  async function sheetChanged() {
    onRefused('send', [], await showRefused(), true);
  }

  /** Sending was refused: the run as it is now, to be calculated again. The answer is the calculation that was refused. */
  async function showRefused(): Promise<string | null> {
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    const now = fresh.ok ? fresh.data : run;
    onChanged(now.status === 'CALCULATED' ? { ...now, needs_recalculation: true, recalculation: 'NEEDED' } : now, null);
    return now.calculated_at;
  }

  async function askSend() {
    setSendFailure(null);
    setSheetRefused(0);
    setNotRead(0);
    accepted.current = undefined;
    if (known?.state === 'OPEN') {
      // It may have been confirmed in another tab or by somebody else since the page was opened.
      const now = await attendance.refresh();
      if (now?.state === 'OPEN' && !withoutSheet(now)) return;
      if (now?.state === 'CHANGED') return sheetChanged();
      // The yes is of an earlier calculation, and this page may not have seen it: its answer was lost, or somebody else did it (q1131-1).
      if (accepted.current && !(await isReadAgain())) return;
    }
    await askLast();
  }

  /** The run as it is now stands on the page, and can still be sent. */
  async function isReadAgain(): Promise<boolean> {
    setBusy('review');
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    setBusy(null);
    if (!fresh.ok) {
      setNotRead((n) => n + 1);
      return false;
    }
    onChanged(fresh.data, null);
    return fresh.data.status === 'CALCULATED' && !mustRecalculate(fresh.data);
  }

  /** The sheet is open: false = not sent now, because it is asked about or refused. Without `unconfirmed` the server does not know how to send it so. */
  function withoutSheet(now: RunAttendance): boolean {
    if (now.unconfirmed === undefined) {
      setSheetRefused((n) => n + 1);
      return false;
    }
    // Nobody of the run is on it, or it was agreed to for exactly these people: the server judges it again.
    if (now.unconfirmed === null || isAccepted(now)) {
      accepted.current = now.attendance_accepted?.check;
      return true;
    }
    setWithout(0);
    return false;
  }

  /** The yes: the run is calculated without their attendance, and its figures are on the screen before it is sent. */
  async function payWithout(mark: string) {
    const outcome = await onCalculate(mark);
    const now = await attendance.refresh();
    if (outcome === 'changed' && now?.state === 'OPEN' && now.unconfirmed) return setWithout((n) => (n ?? 0) + 1);
    setWithout(null);
    // Confirmed meanwhile, or not calculated: the page says it.
    if (outcome !== 'done') return outcome === 'changed' ? sheetChanged() : undefined;
    accepted.current = mark;
    await askLast();
  }

  async function askLast() {
    // Somebody may have repaired it since: asked again before saying no.
    if (stops.items?.length && (await stops.refresh())?.length) return stops.refuse('send', await rereadRun());
    setConfirmSend(true);
  }

  /** Somebody else calculated the run meanwhile: the page behind the dialog shows it as it is now. Which calculation that is. */
  async function rereadRun() {
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    if (fresh.ok) onChanged(fresh.data, null);
    return (fresh.ok ? fresh.data : run).calculated_at;
  }

  /** `acceptRepeats` = the mark of the list that was shown and found right. */
  async function send(acceptRepeats?: string) {
    setBusy('review');
    setSendFailure(null);
    const outcome = await callApi(() => payrollApi.review(client, run.id, { repeats: acceptRepeats, unconfirmed: accepted.current }));
    setBusy(null);
    if (!outcome.ok) {
      if (isSendingStopped(outcome.failure)) {
        setConfirmSend(false);
        setTwice(null);
        const calculatedAt = await rereadRun();
        await stops.refresh();
        stops.refuse('send', calculatedAt);
        return false;
      }
      const sheet = sheetRefusalOf(outcome.failure);
      const repeats = twiceRefusalOf(outcome.failure);
      if (sheet || repeats) {
        setConfirmSend(false);
        // Never sent again by itself: another list is shown and asked about.
        setTwice((before) => (!repeats ? null : repeats === 'CHANGED' ? (before ?? 0) + 1 : 0));
        if (repeats === 'CHANGED') void rereadRun();
        const unpaid = unpaidMonthOf(outcome.failure);
        if (sheet === 'CHANGED' && unpaid) {
          const calculatedAt = await rereadRun();
          setUnpaidMonth((before) => ({ month: unpaid, calculatedAt, count: (before?.count ?? 0) + 1 }));
        } else if (sheet === 'CHANGED') await sheetChanged();
        if (sheet === 'NOT_CONFIRMED') {
          const now = await attendance.refresh();
          // Others are on the open sheet than those agreed to: they are shown, never sent by itself.
          if (now?.state === 'OPEN' && now.unconfirmed && !isAccepted(now)) setWithout(accepted.current ? 1 : 0);
          else if (now?.state === 'CHANGED') await sheetChanged();
          else setSheetRefused((n) => n + 1);
        } else if (sheet) void attendance.refresh();
        return false;
      }
      const people = latePeopleOf(outcome.failure);
      if (!people && !outcome.failure.details.some((detail) => detail.field === 'run' && detail.code === 'ENTRIES_CHANGED')) {
        const now = await sentAnyway(outcome.failure);
        if (now) sent(now);
        else setSendFailure(outcome.failure);
        return false;
      }
      setConfirmSend(false);
      setTwice(null);
      const calculatedAt = await showRefused();
      if (people) onRefused('send', people, calculatedAt);
      else setSendRefused((prev) => ({ count: (prev?.count ?? 0) + 1, calculatedAt }));
      return false;
    }
    sent(outcome.data);
    return false;
  }

  function sent(now: PayrollRun) {
    setConfirmSend(false);
    setTwice(null);
    setSendRefused(null);
    onChanged(now, t('run.done.reviewed'));
  }

  /** The answer was lost, or says only that the run is another one by now: it may have been sent (q1098-6). Null = it was not, or nobody can tell. */
  async function sentAnyway(failure: ApiFailure): Promise<PayrollRun | null> {
    if (!isUnsure(failure) && failure.code !== 'CONFLICT') return null;
    setBusy('review');
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    setBusy(null);
    return fresh.ok && fresh.data.status === 'REVIEWED' && fresh.data.approval_request_id !== run.approval_request_id ? fresh.data : null;
  }

  async function lock() {
    setBusy('lock');
    setLockFailure(null);
    const outcome = await callApi(() => payrollApi.lock(client, run.id));
    setBusy(null);
    if (!outcome.ok) {
      if (isOverHalfAtLock(outcome.failure)) {
        // A court decision was ended after the run was sent: it is open again, and the list says who.
        setConfirmLock(false);
        stops.refuse('lock', await rereadRun());
        return false;
      }
      const refused = lockRefusalOf(outcome.failure);
      if (refused) {
        // The server put the run back to CALCULATED: close the dialog, say who and what to do next, and
        // show the run as it is now (read again; the page keeps its place, no full reload).
        setConfirmLock(false);
        const fresh = await callApi(() => payrollApi.getRun(client, run.id));
        const now: PayrollRun = fresh.ok ? fresh.data : { ...run, status: 'CALCULATED', approved_at: null, needs_recalculation: true, recalculation: 'NEEDED' };
        // Somebody may have calculated it since this page was read: the refusal is about that calculation.
        onRefused('lock', refused, now.calculated_at, sheetRefusalOf(outcome.failure) === 'CHANGED');
        onChanged(now, null);
        return false;
      }
      setLockFailure(outcome.failure);
      return false;
    }
    setConfirmLock(false);
    onChanged(outcome.data, t('run.done.locked'));
    return false;
  }

  /** It was sent, or calculated, elsewhere: show the run as it is now. */
  async function deletionRefused() {
    setDeleting(false);
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    if (fresh.ok) onChanged(fresh.data, null);
  }

  const files = useRunFiles(run);
  const may = useRunRights(run);
  const mayPrepare = may('PREPARE');
  /** Skipping and deleting a run: for the whole company only. */
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  /** Never sent, skipped or locked (T-0244 S9): those buttons are not offered. */
  const trial = isTrial(run);
  const arrow = <ArrowLeftIcon className="ltr:rotate-180" aria-hidden="true" />;
  const mayCalculate = actions.includes('calculate') && mayPrepare && calculateHere;
  const maySend = actions.includes('review') && mayPrepare && !outdated && !trial;
  /** The server does not open the request to him: a role in a pay group is offered no link that ends in "no access". */
  const closedRequest = useGroupRights().byRole && returned.kind === 'unreadable';
  const waitsForApproval = run.status === 'REVIEWED' && !stuck && returned.kind !== 'rejected' && returned.kind !== 'loading' && !closedRequest;
  const calculateWords = busy === 'calculate' ? t('run.calculating') : run.status === 'DRAFT' ? t('run.calculate') : t(stuck ? 'run.processAgain' : 'run.recalculate');
  const asked = waitsForApproval && request.state.status === 'ready' && request.state.data?.request.id === run.approval_request_id ? request.state.data : null;
  /** It is his turn: he decides here, as on the page of the request. The server says so and judges it again. */
  const mayDecide = asked?.can_decide === true && !decision.isTaken(asked.request);
  // A link of the lists asked for a question (`?ask=`): opened once, and only where its button would stand here.
  const search = useLocationSearch();
  const wanted = RUN_ASKS.find((ask) => ask === new URLSearchParams(search).get('ask')) ?? null;
  const unread = wanted === 'send' ? maySend && (attendance.state.status === 'loading' || (stops.items === null && !stops.failed)) : returned.kind === 'loading' || request.state.status === 'loading';
  const askNow = useRef<() => void>(() => {});
  useEffect(() => {
    askNow.current = () => {
      if (wanted === 'send') {
        if (maySend && !busy) void askSend();
      } else if (wanted && mayDecide) setDeciding(wanted === 'approve' ? 'APPROVE' : 'REJECT');
    };
  });
  useEffect(() => {
    if (!wanted || unread) return;
    const rest = new URLSearchParams(window.location.search);
    rest.delete('ask');
    const query = rest.toString();
    navigate(`${window.location.pathname}${query ? `?${query}` : ''}`, { replace: true });
    askNow.current();
  }, [wanted, unread]);
  // The one next step of the run: calculate it, send it, open its approval, lock it, pay it.
  let main: ReactNode = null;
  if (maySend) {
    main = (
      <>
        {possibly && mayCalculate ? (
          <Button type="button" variant="outline" className="max-md:h-11" disabled={!!busy} onClick={() => void onCalculate()}>
            <CalculatorIcon aria-hidden="true" />
            {calculateWords}
          </Button>
        ) : null}
        <Button ref={mainRef} type="button" className="max-md:h-11" disabled={!!busy} onClick={() => void askSend()}>
          {busy === 'calculate' && !possibly ? calculateWords : t('runPage.send')}
          {arrow}
        </Button>
      </>
    );
  } else if (mayCalculate) {
    main = (
      <Button ref={mainRef} type="button" className="max-md:h-11" disabled={!!busy} onClick={() => void onCalculate()}>
        <CalculatorIcon aria-hidden="true" />
        {calculateWords}
      </Button>
    );
  } else if (mayDecide) {
    main = (
      <>
        <Button type="button" className="max-md:h-11" disabled={!!busy} onClick={() => setDeciding('APPROVE')}>
          {t('runPage.approve')}
          {arrow}
        </Button>
        <Button type="button" variant="outline" className="max-md:h-11" disabled={!!busy} onClick={() => setDeciding('REJECT')}>
          {t('runPage.reject')}
        </Button>
      </>
    );
  } else if (waitsForApproval && run.approval_request_id) {
    main = (
      <Button asChild className="max-md:h-11">
        <Link href={APPROVALS_PATHS.request(run.approval_request_id)}>
          {t('runPage.openRequest')}
          {arrow}
        </Link>
      </Button>
    );
  } else if (actions.includes('lock') && may('LOCK') && !trial) {
    main = (
      <Button type="button" className="max-md:h-11" disabled={!!busy} onClick={() => setConfirmLock(true)}>
        {t('run.lock')}
        {arrow}
      </Button>
    );
  } else if (
    // A run that pays nobody has no payment step (T-0250 S1).
    actions.includes('payments') && !isNobodyToPay(run) && run.payment && run.payment.state !== 'NOT_TRACKED' && may('VIEW')
  ) {
    main = (
      <Button asChild className="max-md:h-11">
        <Link href={PAYROLL_PATHS.payments(run.id)}>
          {t('runPage.toPayment')}
          {arrow}
        </Link>
      </Button>
    );
  }

  // A dialog opens once the menu has given the focus back to its button: that is where the focus returns to later.
  const afterMenu = (open: () => void) => {
    next.current = open;
  };
  const steps = [
    asked?.can_return && !decision.isTaken(asked.request) ? (
      <DropdownMenuItem key="return" onSelect={() => afterMenu(() => setDeciding('RETURN'))}>
        <CornerUpLeftIcon className="ltr:-scale-x-100" aria-hidden="true" />
        {t('runPage.return')}
      </DropdownMenuItem>
    ) : null,
    mayDecide ? (
      <DropdownMenuItem key="request" asChild>
        <Link href={APPROVALS_PATHS.request(asked.request.id)}>
          <InboxIcon aria-hidden="true" />
          {t('runPage.openRequest')}
        </Link>
      </DropdownMenuItem>
    ) : null,
    maySend && mayCalculate && !possibly ? (
      <DropdownMenuItem key="calc" onSelect={() => void onCalculate()}>
        <CalculatorIcon aria-hidden="true" />
        {t('run.recalculate')}
      </DropdownMenuItem>
    ) : null,
    files.handover ? (
      <DropdownMenuItem key="handover" asChild>
        <Link href={PAYROLL_PATHS.handover(run.id)}>
          <ClipboardListIcon aria-hidden="true" />
          {t('hs.title')}
        </Link>
      </DropdownMenuItem>
    ) : null,
    files.bankFile ? (
      <DropdownMenuItem key="wps" onSelect={() => afterMenu(() => onBankFile())}>
        <DownloadIcon aria-hidden="true" />
        {t('run.wps')}
      </DropdownMenuItem>
    ) : null,
    files.report ? (
      <DropdownMenuItem key="report" asChild>
        <Link href={`${REPORT_PATHS.report('PAYROLL')}${filtersQuery({ legal_entity_id: run.legal_entity_id, run_id: run.id })}`}>
          <FileSpreadsheetIcon aria-hidden="true" />
          {t('run.report')}
        </Link>
      </DropdownMenuItem>
    ) : null,
  ];
  const ofPage = pageItems.map(({ key, icon: Icon, label, onSelect }) => (
    <DropdownMenuItem key={key} onSelect={() => afterMenu(onSelect)}>
      <Icon aria-hidden="true" />
      {label}
    </DropdownMenuItem>
  ));
  const endings = [
    run.status === 'LOCKED' && permissions.can(PERMISSION.payrollRunReopen) ? (
      <DropdownMenuItem key="reopen" onSelect={() => afterMenu(() => setReopening(true))}>
        <LockOpenIcon aria-hidden="true" />
        {t('reopen.button')}
      </DropdownMenuItem>
    ) : null,
    mayManage && maySkip(run) && !trial ? (
      <DropdownMenuItem key="skip" onSelect={() => afterMenu(() => setSkipping(true))}>
        <CalendarOffIcon aria-hidden="true" />
        {t('skip.button')}
      </DropdownMenuItem>
    ) : null,
    mayManage && isDeletable(run) ? (
      <DropdownMenuItem key="delete" onSelect={() => afterMenu(() => setDeleting(true))}>
        <Trash2Icon aria-hidden="true" />
        {t('drop.button')}
      </DropdownMenuItem>
    ) : null,
    // It cannot be deleted: the arrow keys and a screen reader still reach it, and it says why (q955-4).
    mayManage && isOpenRun(run) && wasSent(run) ? (
      <DropdownMenuItem key="whyNot" aria-disabled="true" className="max-w-72 items-start text-muted-foreground" onSelect={(event) => event.preventDefault()}>
        <Trash2Icon className="mt-0.5" aria-hidden="true" />
        <span className="whitespace-normal">
          {t('drop.button')}
          {t('common.comma')}
          <span className="block text-xs">{t('drop.whyNot')}</span>
        </span>
      </DropdownMenuItem>
    ) : null,
  ];
  const groups = [steps, ofPage, endings].map((items) => items.filter(Boolean)).filter((items) => items.length > 0);
  const menu =
    groups.length > 0 ? (
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button type="button" variant="outline" className="w-(--button-height) px-0 max-md:size-11" disabled={!!busy} aria-label={t('runPage.more')} title={t('runPage.more')}>
            <EllipsisVerticalIcon aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="max-w-80"
          onCloseAutoFocus={() => {
            next.current?.();
            next.current = null;
          }}
        >
          {groups.map((items, index) => (
            <Fragment key={index}>
              {index > 0 ? <DropdownMenuSeparator /> : null}
              {items}
            </Fragment>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    ) : null;

  return (
    <>
      {header({ main, menu })}
      <div ref={linesRef} tabIndex={-1} data-run-lines="" className="outline-none flex flex-col gap-2 not-empty:mb-4">
        <ReturnLine run={run} returned={returned} onDetails={onReturnDetails} />
        {waitsForSheet ? (
          // Not sent or not locked, because the attendance sheet of the month is open: what to do, in its order (T-0149).
          <RunLine key="sheet" tone="danger" turn={sheetRefused + (refusedLate?.count ?? 0)} actions={<SheetLinks run={run} attendance={known} openOnly />}>
            <span className="font-semibold">{t(refusedLate?.at === 'lock' ? 'lock.refusedTitle' : 'send.refusedTitle')}</span>{' '}
            {t('runPage.line.sheetOpen', { month: monthLabel(run.month) })}
          </RunLine>
        ) : null}
        {unpaidMonth && run.status === 'CALCULATED' && !calculatedSince(run, unpaidMonth.calculatedAt) ? (
          <RunLine
            key="unpaid"
            tone="danger"
            turn={unpaidMonth.count}
            actions={
              run.pay_group_id ? (
                <Button asChild size="sm" variant="outline" className="max-md:h-11">
                  <Link href={PAYROLL_PATHS.groupRuns(run.pay_group_id)}>{t('runPage.line.toGroupRuns')}</Link>
                </Button>
              ) : null
            }
          >
            <span className="font-semibold">{t('send.refusedTitle')}</span>{' '}
            {t(isDeletable(run) ? 'runPage.line.unpaidMonth' : 'runPage.line.unpaidMonthSent', { month: monthLabel(unpaidMonth.month) })}
          </RunLine>
        ) : null}
        {late && !waitsForSheet ? <LateChangesLine late={late} mayManage={mayPrepare} calculating={calculating} onCalculate={() => void onCalculate()} onDetails={onLateDetails} /> : null}
        {possibly && !late && !waitsForSheet && sendRefused === 0 ? (
          <RunLine key="possibly" tone="warning">
            {words('line.possibly')}
          </RunLine>
        ) : null}
        {run.needs_recalculation && sendRefused > 0 && !late ? (
          <RunLine key="entries" tone="danger" turn={sendRefused}>
            <span className="font-semibold">{t('send.refusedTitle')}</span> {t('send.refused')}
          </RunLine>
        ) : null}
        {notRead > 0 && run.status === 'CALCULATED' ? (
          <RunLine key="unread" tone="danger" turn={notRead} actions={<LineButton onClick={() => void askSend()}>{t('approval.retry')}</LineButton>}>
            {t('send.unread')}
          </RunLine>
        ) : null}
        {decision.isLate ? (
          <RunLine key="decided" tone="info" actions={<LineButton onClick={decision.readAgain}>{t('runPage.decided.again')}</LineButton>}>
            {t('runPage.decided.late')}
          </RunLine>
        ) : null}
        {lines}
        <CalculateFailure failure={calculateFailure} />
        {deciding && asked ? (
          <Suspense fallback={null}>
            <RunDecision
              run={run}
              entityName={entityName}
              request={asked.request}
              decision={deciding}
              paid={paid}
              onPaidAgain={() => {
                onPaidAgain();
                void rereadRun();
              }}
              onClose={() => setDeciding(null)}
              onStale={() => {
                setDeciding(null);
                decision.readAgain();
              }}
              onDecided={(next) => {
                setDeciding(null);
                onChanged(run, t(`runPage.decided.${deciding}`));
                void decision.decided(asked.request, next);
                // The button that asked is gone with the question.
                requestAnimationFrame(() => {
                  if (document.activeElement === document.body) linesRef.current?.focus();
                });
              }}
            />
          </Suspense>
        ) : null}
        {reopening ? (
          <Suspense fallback={null}>
            <ReopenRunDialog
              run={run}
              onClose={() => setReopening(false)}
              onReopened={(next) => {
                setReopening(false);
                onChanged(next, t('reopen.done'));
              }}
              onRefused={() => {
                setReopening(false);
                void rereadRun();
              }}
            />
          </Suspense>
        ) : null}
        {skipping ? (
          <Suspense fallback={null}>
            <SkipRunDialog
              run={run}
              onClose={() => setSkipping(false)}
              onSkipped={(next) => {
                setSkipping(false);
                onChanged(next, t('skip.done'));
              }}
              onRefused={() => {
                setSkipping(false);
                void rereadRun();
              }}
            />
          </Suspense>
        ) : null}
        {deleting ? (
          <DeleteRunDialog
            run={run}
            onClose={() => setDeleting(false)}
            onDeleted={() => {
              rememberDeleted(run);
              // Back must not lead to a run that is gone.
              navigate(PAYROLL_PATHS.monthRuns({ month: run.month }), { replace: true });
            }}
            onRefused={() => void deletionRefused()}
          />
        ) : null}
        {confirmSend ? (
          <DrawerForm
            title={t('send.title')}
            description={t('send.description')}
            saving={busy === 'review'}
            savingLabel={t('send.saving')}
            failure={isRunBusy(sendFailure) || trialRefusalOf(sendFailure) ? null : sendFailure}
            // Nothing is typed here that could be lost.
            unsaved={false}
            onClose={() => setConfirmSend(false)}
            onSubmit={() => send()}
            submitLabel={t('send.confirm')}
            // Not before the warnings of this very calculation are on screen (q955-6).
            // And not while nobody can say who is left out (q1084-2).
            submitDisabled={payslips.status !== 'ready' || paid.state === 'checking' || paid.state === 'failed'}
          >
            {isRunBusy(sendFailure) ? <RunBusy at="send" /> : null}
            <TrialRefusalMessage failure={sendFailure} run={run} />
            <WhichRun run={run} entityName={entityName} />
            <PaidDoubt
              paid={paid}
              failed={t('runPage.paid.failed')}
              onRetry={() => {
                onPaidAgain();
                void rereadRun();
              }}
            />
            <InDoubt state={payslips} onRetry={onPayslipsAgain} />
            {sendNotes}
            {paid.state === 'known' || paid.state === 'whole' ? <FactRows facts={paidFacts(paid, t)} /> : null}
          </DrawerForm>
        ) : null}
        {without !== null && known?.unconfirmed ? (
          <UnconfirmedDialog
            run={run}
            data={known}
            changed={without}
            calculating={calculating}
            onAgain={attendance.refresh}
            onProceed={(mark) => void payWithout(mark)}
            onClose={() => {
              setWithout(null);
              requestAnimationFrame(() => mainRef.current?.focus());
            }}
          />
        ) : null}
        {twice !== null ? (
          <PaidTwiceDialog
            changed={twice}
            read={() => readRepeats(client, run.id, () => readPayslips(client, run.id))}
            sending={busy === 'review'}
            failure={sendFailure}
            onSend={(mark) => void send(mark)}
            onNobody={() => {
              setTwice(null);
              setConfirmSend(true);
              void rereadRun();
            }}
            onReview={() => {
              setTwice(null);
              onReviewEntries();
            }}
            onClose={() => {
              setTwice(null);
              requestAnimationFrame(() => mainRef.current?.focus());
            }}
          />
        ) : null}
        {confirmLock ? (
          <FormDialog
            title={t('lock.title')}
            description={t('lock.description')}
            saving={busy === 'lock'}
            failure={isRunBusy(lockFailure) || trialRefusalOf(lockFailure) ? null : lockFailure}
            hasErrors={false}
            onClose={() => setConfirmLock(false)}
            onSubmit={lock}
            submitLabel={t('lock.confirm')}
            submitVariant="destructive"
            // A trial run of the legal entity must be deleted first: pressing again cannot help.
            hideSubmit={trialRefusalOf(lockFailure) === 'TRIAL_RUN_EXISTS'}
          >
            {isRunBusy(lockFailure) ? <RunBusy at="lock" /> : null}
            <TrialRefusalMessage failure={lockFailure} run={run} />
            <ul className="list-disc ps-5 text-sm text-muted-foreground">
              <li>{t('lock.point1')}</li>
              <li>{t('lock.point2')}</li>
              <li>{t('lock.point3')}</li>
            </ul>
            <div className="*:my-0">
              <AllowedByCourt items={stops.allowed} />
            </div>
          </FormDialog>
        ) : null}
      </div>
    </>
  );
}

/** Before sending: by name, whose amount may be wrong. The other warnings are only counted. */
function InDoubt({ state, onRetry }: { state: RunData['payslipsNow']; onRetry: () => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useRunDirectory();
  if (state.status === 'loading') return <p role="status" className="text-sm text-muted-foreground">{t('money.checking')}</p>;
  if (state.status === 'failed') {
    return (
      <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center justify-between gap-2">
        <p>{t('runPage.sendUnread')}</p>
        <LineButton onClick={onRetry}>{t('approval.retry')}</LineButton>
      </InlineMessage>
    );
  }
  const people = state.data.payslips.filter((payslip) => moneyWarnings(payslip).length > 0);
  if (people.length === 0) return null;
  return (
    <InlineMessage tone="danger" role="alert">
      <p className="font-semibold">{t('money.beforeSend')}</p>
      <ul className="max-h-48 list-disc overflow-y-auto ps-5">
        {people.map((payslip) => {
          const person = directory.byId.get(payslip.employee_id);
          return (
            <li key={payslip.employee_id}>
              {person ? pick(person.full_name_ar, person.full_name_en) : <bdi dir="ltr">{payslip.employee_code}</bdi>}:{' '}
              {moneyWarnings(payslip).map((code) => t(`money.short.${code}`)).join(t('common.comma'))}
            </li>
          );
        })}
      </ul>
    </InlineMessage>
  );
}
