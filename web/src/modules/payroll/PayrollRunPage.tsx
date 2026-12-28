import {
  BanknoteIcon,
  CalculatorIcon,
  CalendarOffIcon,
  ChevronDownIcon,
  ClipboardListIcon,
  DownloadIcon,
  FileSpreadsheetIcon,
  LockIcon,
  LockOpenIcon,
  PlusIcon,
  SendIcon,
  Trash2Icon,
  TriangleAlertIcon,
  UsersIcon,
} from 'lucide-react';
import type { ApiClient } from '@datropix/api-client';
import { Fragment, type ReactNode, Suspense, lazy, useEffect, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { Badge, CheckboxField, FilterTabs, FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { REPORT_PATHS } from '@/modules/reports/paths';
import { filtersQuery } from '@/modules/reports/reportsModel';
import { useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import { CarriedForwardNote } from './CarriedForward';
import { CellEntriesDialog } from './CellEntriesDialog';
import { AmountButton, AmountPanel, TotalPanel } from './AmountPanel';
import type { ItemGroups } from './amountParts';
import { DeleteRunDialog, isDeletable, rememberDeleted, wasSent } from './DeleteRun';
import { EmployeePayPanel } from './EmployeePayPanel';
import { EditEntryButton, EditEntryDialog } from './EntryList';
import { DeleteEntryDialog, EntryDialog } from './EntryDialog';
import { type EntryFileEnd, EntryFileSection } from './EntryFileDialog';
import { EntryFilesButton, EntryFilesDialog, hasFiles } from './EntryFiles';
import { LegalHint, LegalHintsNote, LegalHintsProvider } from './LegalHints';
import { PAYROLL_PATHS } from './paths';
import { ReturnNotice, type RunRequest, type RunReturn, runReturnOf, useRunRequest } from './ReturnedRun';
import { ApprovalProgress } from './ApprovalProgress';
import { AddEntryButton, CalculateFailure, ClosedNote, PhoneEntries, UncalculatedBar, EntryMarks } from './RunTableEntries';
import { entryRefusalOf, isOpenRun } from './entryMonth';
import { type LateChanges, type LatePerson, isRunBusy, lateDifferences, lateNow, latePeopleOf, lockRefusalOf } from './lateChanges';
import { LateChangesPanel, RunBusy } from './LateChangesPanel';
import { PAYROLL_MAX_PAGE, payrollApi } from './payrollApi';
import {
  actionsFor,
  carriedOf,
  carriedTotal,
  comparedItems,
  comparisonByEmployee,
  distinctLabels,
  type ItemGroup,
  isChanged,
  itemAmounts,
  itemColumns,
  itemKey,
  notPricedInRun,
  notPricedText,
  payslipColumns,
  formatHours,
} from './payrollModel';
import {
  ENTRY_KINDS,
  type ComparisonItem,
  type EntryKind,
  type PayrollRun,
  type Payslip,
  type PayslipEmployee,
  type RunAttendance,
  type RunColumns,
  type RunComparison,
  type RunEntry,
  type RunEntryList,
} from './payrollTypes';
import {
  PhoneNet,
  RunStatusBadge,
  RunSteps,
  Sar,
  moneyClasses,
  tdClasses,
  thClasses,
  useLegalEntities,
  useLineLabel,
  CorrectedNote,
  EntryValue,
} from './payrollUi';
import { reopenedSinceSent } from './reopen/reopenModel';
import { useReturnToRow } from './returnToRow';
import { RunSummary } from './RunSummary';
import { RunExclusions } from './holds/RunExclusions';
import { isTrial, trialRefusalOf } from './trial/trialModel';
import { TrialBadge, TrialRefusalMessage, TrialRunNote } from './trial/TrialUi';
import { NobodyToPayNote, PayGroupBadge, isNobodyToPay, usePayGroups } from './payGroups/PayGroupUi';
import { RunDayRulesNote } from './calcSettings/calcSettingsUi';
import { MoneyWarnings, generalWarnings, moneyWarnings } from './MoneyWarnings';
import { CarriedSalaries } from './payments/CarriedSalaries';
import { PaidTwiceDialog } from './PaidTwiceDialog';
import { type LoadedRunAttendance, readRepeats, sheetRefusalOf, twiceRefusalOf, useRunAttendance } from './runAttendance';
import { RunAttendanceBlock, SheetLinks, SheetOvertime } from './RunAttendanceBlock';
import { HalfMoves, useHalfMoves } from './sending/HalfMoves';
import { type LoadedStops, SendingStops, useSendingStops } from './sending/SendingStops';
import { isOverHalfAtLock, isSendingStopped } from './sending/sendingModel';
import { hasDayChanges, paidDaysText } from './WorkDays';
import { type Chosen, PickBox, PrintResult, SelectionBar, usePayslipPrint } from './RunSelection';
import { ROW_FACTS, type RowFact, factText } from './runSelectionModel';
import { RunTableActions } from './RunTableActions';
import { RunRowMenu } from './RunRowMenu';
import { extraOffered, groupTotal, groupedColumns, groupedItems, rowGroupTotals, runGroupTotals, totalAmount } from './groupedTable';
import { useIdSearch } from './useIdSearch';
import { SortButton, TableTools, ariaSort, useTableView } from './RunTableView';
import {
  type ColumnId,
  DEFAULT_VIEW,
  FILTER_FACTS,
  type FilterFact,
  type FilterOption,
  type Filters,
  type SortBy,
  type TotalColumn,
  filterOptions,
  isFactColumn,
  isItemColumn,
  isTotalColumn,
  offeredColumns,
  passes,
  sorted,
  validFilters,
} from './tableView';
import { type ChangedEntry, uncalculatedChanges, withDeleted, withEdited } from './runEntries';
import { maySkip } from './skip/skipModel';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Only for a locked or a reopened run, and only with their rights (T-0244 S2): their own chunks. */
const ReopenRunDialog = lazy(() => import('./reopen/ReopenRunDialog').then((module) => ({ default: module.ReopenRunDialog })));
const ReopenHistory = lazy(() => import('./reopen/ReopenHistory').then((module) => ({ default: module.ReopenHistory })));
/** Only for an open run never sent, or a skipped one (T-0244 S5): their own chunks. */
const SkipRunDialog = lazy(() => import('./skip/SkipRunDialog').then((module) => ({ default: module.SkipRunDialog })));
const SkippedRun = lazy(() => import('./skip/SkippedRun').then((module) => ({ default: module.SkippedRun })));
/** Only for a calculated run and a holder of payroll.run.export (T-0244 S9): its own chunk. */
const SummaryPdfButton = lazy(() => import('./trial/SummaryPdfButton').then((module) => ({ default: module.SummaryPdfButton })));
/** The bank file (WPS) and the Mudad pre-check (T-0244 S9a): their own chunk, loaded when somebody asks. */
const BankFileDialog = lazy(() => import('./bankFile/BankFileDialog').then((module) => ({ default: module.BankFileDialog })));
const MudadCheckSection = lazy(() => import('./bankFile/MudadCheck').then((module) => ({ default: module.MudadCheckSection })));

type Tab = 'employees' | 'entries';

/** `/payroll/runs/<id>` — one run: progress, totals, actions by status, the table per employee, one-off entries. */
export function PayrollRunPage({ runId }: { runId: string }) {
  const client = useApiClient();
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  return <RunView run={run.state.data} onRun={run.setData} onReload={run.reload} />;
}

function RunView({ run, onRun, onReload }: { run: PayrollRun; onRun: (next: PayrollRun) => void; onReload: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const entities = useLegalEntities();
  // T-0250 S1: the run names its pay group once its legal entity has one besides the default group.
  const payGroups = usePayGroups(run.legal_entity_id);
  const monthLabel = useMonthLabel();
  const permissions = usePermissions();
  const [tab, setTab] = useState<Tab>('employees');
  const [notice, setNotice] = useState<string | null>(null);
  const entries = useApiLoad(() => payrollApi.listEntries(client, run.id), [client, run.id]);
  const entriesTurn = useRef(0);
  const [changedEntries, setChangedEntries] = useState<ChangedEntry[]>([]);
  const [chosen, setChosen] = useState<Chosen>(new Map());
  const [calculating, setCalculating] = useState(false);
  const [calculateFailure, setCalculateFailure] = useState<ApiFailure | null>(null);
  const [lateChanges, setLate] = useState<LateChanges | null>(null);
  const late = lateNow(lateChanges, run);
  const refused = late?.step === 'refused' ? late : null;
  const request = useRunRequest(run);
  const returned = runReturnOf(run, request);
  const attendance = useRunAttendance(run);
  const stops = useSendingStops(run);
  const sectionsRef = useRef<HTMLDivElement>(null);

  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  // The entries are money: their own right (T-0244 S3); calculating and sending stay with mayManage.
  const holdsAmountsRight = permissions.can(PERMISSION.payrollRunEditAmounts);
  // A trial run takes no entry at all (T-0244 S9, server 409 TRIAL_RUN): they would be deleted with it.
  const mayEditAmounts = holdsAmountsRight && !isTrial(run);
  const open = isOpenRun(run);
  const items = entries.state.status === 'ready' ? entries.state.data.items : [];
  const halves = useHalfMoves(run, items, open && mayEditAmounts && entries.state.status === 'ready');
  const changes = uncalculatedChanges(items, changedEntries, run.calculated_at);
  const changed = run.needs_recalculation || changes.added + changes.edited + changes.removed > 0;
  // A run that was never calculated has its own button above until something is entered.
  const bar = open && !refused && (run.status === 'DRAFT' ? mayManage && changes.added > 0 : changed);

  /** Read again without clearing the screen: someone else may have added items. */
  async function refreshEntries() {
    const turn = ++entriesTurn.current;
    const fresh = await callApi(() => payrollApi.listEntries(client, run.id));
    // A change made meanwhile is newer than this answer.
    if (fresh.ok && turn === entriesTurn.current) entries.setData(fresh.data);
  }

  /** Shows a change at once; what it means for the hints beside the entries only the server knows. */
  function showEntries(next: RunEntry[]) {
    if (entries.state.status !== 'ready') return entries.reload();
    entries.setData({ ...entries.state.data, items: next });
    void refreshEntries();
  }

  /** Entries changed, or the run closed meanwhile: its status and recalculation flag come from the server. */
  async function reread(message: string | null) {
    setNotice(message);
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    if (fresh.ok) onRun(fresh.data);
    // After a change the old recalculation flag must not stay on screen; after a refusal the open form must.
    else if (message) onReload();
  }

  async function calculate() {
    setCalculating(true);
    setCalculateFailure(null);
    // After a refusal HR sees who changed and by how much: the payslips before and after.
    const before = refused ? await readPayslips(client, run.id) : null;
    const outcome = await callApi(() => payrollApi.calculate(client, run.id));
    const after = before?.ok && outcome.ok ? await readPayslips(client, run.id) : null;
    setCalculating(false);
    if (!outcome.ok) {
      setCalculateFailure(outcome.failure);
      if (entryRefusalOf(outcome.failure.details) === 'closed') void reread(null);
      return;
    }
    setLate(
      refused && {
        step: 'compared',
        differences: before?.ok && after?.ok ? lateDifferences(refused.people, before.data.payslips, after.data.payslips) : null,
        netBefore: run.net_total,
        calculatedAt: outcome.data.calculated_at,
      },
    );
    onRun(outcome.data);
    setNotice(t('run.done.calculated'));
    void refreshEntries();
  }

  function saved(entry: RunEntry, now: PayrollRun) {
    showEntries([...items, entry]);
    void reread(t(now.status === 'DRAFT' ? 'saved.draft' : 'saved.calculated'));
  }

  function savedMany(added: RunEntry[]) {
    showEntries([...items, ...added]);
    // Done for this group: the bar with the recalculation takes its place.
    setChosen(new Map());
    void reread(t('saved.many', { count: added.length }));
  }

  function fileClosed({ saved: count, reread: doubt }: EntryFileEnd) {
    if (count > 0 || doubt) {
      void refreshEntries();
      void reread(count > 0 ? t('excel.saved', { count }) : null);
    }
  }

  function removed(entry: RunEntry) {
    showEntries(items.filter((item) => item.id !== entry.id));
    setChangedEntries((prev) => withDeleted(prev, entry, run.calculated_at));
    void reread(t('saved.deleted'));
  }

  function edited(before: RunEntry, after: RunEntry) {
    showEntries(items.map((item) => (item.id === after.id ? after : item)));
    setChangedEntries((prev) => withEdited(prev, before, after, run.calculated_at));
    void reread(t('saved.edited'));
  }

  const month: RunMonth = {
    run,
    entries,
    items,
    editable: open && mayEditAmounts,
    changed,
    onSaved: saved,
    onSavedMany: savedMany,
    onDeleted: removed,
    onEdited: edited,
    onEntryStale: () => void refreshEntries(),
    isNew: changes.isNew,
    onFilesClosed: () => void refreshEntries(),
    onStale: () => void reread(null),
  };

  return (
    <LegalHintsProvider warnings={entries.state.status === 'ready' ? entries.state.data.legal_warnings : undefined}>
      <PageHeader
        title={t('run.title', { month: monthLabel(run.month) })}
        subtitle={
          <span className="inline-flex flex-wrap items-center gap-2">
            {entities.name(run.legal_entity_id)}
            <RunStatusBadge status={run.status} />
            <TrialBadge run={run} />
            <PayGroupBadge run={run} groups={payGroups.groups} />
          </span>
        }
      />
      <p className="mb-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
        {run.calculated_at && permissions.can(PERMISSION.payrollReportRead) ? (
          <Link
            href={`${REPORT_PATHS.report('PAYROLL')}${filtersQuery({ legal_entity_id: run.legal_entity_id, run_id: run.id })}`}
            className="inline-flex items-center gap-1 text-primary underline-offset-4 hover:underline"
          >
            <FileSpreadsheetIcon className="size-4" aria-hidden="true" />
            {t('run.report')}
          </Link>
        ) : null}
      </p>
      {run.status === 'SKIPPED' ? (
        // A skipped month has no totals, tabs or steps (u831-6): what it is, the notice, and earlier reopenings.
        <>
          <Suspense fallback={null}>
            <SkippedRun
              run={run}
              onUnskipped={(next) => {
                onRun(next);
                setNotice(t('skip.undo.done'));
              }}
              onStale={() => void reread(null)}
            />
          </Suspense>
          <Notice text={notice} />
          {(run.reopen_count ?? 0) > 0 ? (
            <Suspense fallback={null}>
              <ReopenHistory run={run} />
            </Suspense>
          ) : null}
        </>
      ) : (
        <>
          <RunSteps run={run} />
          {run.previous_month_skipped ? (
            <InlineMessage tone="info" className="mb-4">
              {t('skip.previousSkipped', { month: monthLabel(run.previous_month_skipped) })}
            </InlineMessage>
          ) : null}
          <Notice text={notice} />
          <TrialRunNote run={run} />
          <NobodyToPayNote run={run} />
          <RunDayRulesNote run={run} />
          <RunAttendanceBlock run={run} attendance={attendance} editable={open && mayManage && holdsAmountsRight} onRun={onRun} />
          <HalfMoves
            halves={halves}
            run={run}
            onEdited={edited}
            onDeleted={removed}
            onStale={() => {
              void refreshEntries();
              void reread(null);
            }}
          />
          <SendingStops
            halves={halves}
            stops={stops}
            run={run}
            entries={items}
            editable={open && mayEditAmounts}
            onEdited={edited}
            onDeleted={removed}
            onStale={() => {
              void refreshEntries();
              void reread(null);
            }}
          />
          {(run.reopen_count ?? 0) > 0 ? (
            <Suspense fallback={null}>
              <ReopenHistory run={run} />
            </Suspense>
          ) : null}
          <RunActions
            stops={stops}
            run={run}
            returned={returned}
            request={request}
            entityName={entities.name(run.legal_entity_id)}
            late={late}
            onRefused={(at, people, sheet) => setLate({ step: 'refused', at, people, count: (refused?.count ?? 0) + 1, sheet })}
            attendance={attendance}
            onReviewEntries={() => {
              setTab('entries');
              requestAnimationFrame(() => {
                sectionsRef.current?.focus();
                sectionsRef.current?.scrollIntoView?.({ block: 'start' });
              });
            }}
            calculating={calculating}
            calculateHere={!refused}
            outdated={open && changed}
            calculateFailure={bar ? null : calculateFailure}
            onCalculate={() => void calculate()}
            onChanged={(next, message) => {
              onRun(next);
              setNotice(message);
            }}
          />
          {/* Above the totals and in none of them (spec 16 §6.3); read again with every new state of the run. */}
          <CarriedSalaries key={`${run.status}-${run.calculated_at ?? ''}`} run={run} className="mb-4" />
          <RunTotals run={run} outdated={open && changed} />
          {/* What an approver reads (T-0244 S1): read again with every calculation; hidden from a reader without the right. */}
          {run.calculated_at ? <RunSummary key={run.calculated_at} run={run} outdated={open && changed} /> : null}
          {run.calculated_at ? <RunExclusions key={`exclusions-${run.calculated_at}`} run={run} outdated={open && changed} /> : null}
          {run.warning_count > 0 ? (
            <InlineMessage tone="warning" role="status" className="mb-4">
              {t(actionsFor(run.status).includes('entries') ? 'run.openWarnings' : 'run.keptWarnings', { count: run.warning_count })}
            </InlineMessage>
          ) : null}
          {run.calculated_at && permissions.can(PERMISSION.payrollRunRead) ? (
            <Suspense fallback={null}>
              <MudadCheckSection key={`mudad-${run.calculated_at}`} run={run} outdated={open && changed} />
            </Suspense>
          ) : null}
          <EntryFileSection
            run={run}
            editable={open && mayEditAmounts}
            onClosed={fileClosed}
            onCalculate={() => {
              // If calculating fails, the bar still says which items are not in the numbers.
              void refreshEntries();
              void calculate();
            }}
          />
          <LegalHintsNote items={items} onShow={tab === 'entries' ? null : () => setTab('entries')} />
          <div ref={sectionsRef} tabIndex={-1} className="scroll-mt-24 outline-none">
            <FilterTabs<Tab>
              label={t('run.sections')}
              value={tab}
              onChange={setTab}
              tabs={[
                { key: 'employees', label: t('run.tab.employees') },
                { key: 'entries', label: t('run.tab.entries') },
              ]}
            />
          </div>
          {isTrial(run) && open ? (
            <InlineMessage tone="info" className="mb-4">
              {t('trial.noEntries')}
            </InlineMessage>
          ) : returned.kind === 'loading' ? null : (
            <ClosedNote run={run} returned={returned} mayManage={mayManage} mayEdit={mayEditAmounts} />
          )}
          {tab === 'employees' ? <EmployeesSection month={month} changedEntries={changedEntries} chosen={chosen} onChosen={setChosen} /> : (
            <>
              {attendance.state.status === 'ready' && attendance.state.data.overtime.length > 0 ? (
                <div className="mb-4">
                  <SheetOvertime attendance={attendance.state.data} open />
                </div>
              ) : null}
              <EntriesPanel month={month} />
            </>
          )}
          {bar ? (
            <UncalculatedBar
              run={run}
              changes={changes}
              mayManage={mayManage}
              calculating={calculating}
              failure={calculateFailure}
              // One bar at a time at the bottom of the window.
              pinned={tab !== 'employees' || chosen.size === 0}
              onCalculate={() => void calculate()}
            />
          ) : null}
        </>
      )}
    </LegalHintsProvider>
  );
}

/** The run with its one-off entries, as the table and the full list of entries share them. */
interface RunMonth {
  run: PayrollRun;
  entries: ReturnType<typeof useApiLoad<RunEntryList>>;
  items: RunEntry[];
  editable: boolean;
  /** Entries changed after the calculation. */
  changed: boolean;
  onSaved: (entry: RunEntry, now: PayrollRun) => void;
  onSavedMany: (entries: RunEntry[]) => void;
  onDeleted: (entry: RunEntry) => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  /** Somebody else changed an entry: the list is read again. */
  onEntryStale: () => void;
  /** This entry is not in the numbers yet. */
  isNew: (entry: RunEntry) => boolean;
  /** The files of an entry may have changed: their number is read again. */
  onFilesClosed: () => void;
  /** The run is no longer open: the page reads its status again. */
  onStale: () => void;
}

// --- actions ---------------------------------------------------------------------------------------

function RunActions({
  run,
  returned,
  request,
  entityName,
  late,
  onRefused,
  attendance,
  stops,
  onReviewEntries,
  calculating,
  calculateHere,
  outdated,
  calculateFailure,
  onCalculate,
  onChanged,
}: {
  run: PayrollRun;
  returned: RunReturn;
  /** The run's last approval request: how far its approval is (T-0235). */
  request: RunRequest;
  entityName: string;
  /** The pay changed after the calculation: who, why and, once calculated again, by how much. */
  late: LateChanges | null;
  onRefused: (at: 'send' | 'lock', people: LatePerson[], sheet?: boolean) => void;
  attendance: LoadedRunAttendance;
  /** Who does not let the run be sent (T-0229): shown above the buttons. */
  stops: LoadedStops;
  /** Leads to the entries of the month. */
  onReviewEntries: () => void;
  calculating: boolean;
  /** False while the refusal has the button. */
  calculateHere: boolean;
  /** The figures are older than the last change: calculating takes the place of sending (T-0230). */
  outdated: boolean;
  calculateFailure: ApiFailure | null;
  onCalculate: () => void;
  onChanged: (next: PayrollRun, message: string | null) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  // Returned, but the run did not open by itself: calculating opens it (T-0185).
  const stuck = run.status === 'REVIEWED' && returned.kind === 'returned';
  const actions: ReturnType<typeof actionsFor> = stuck ? ['calculate'] : actionsFor(run.status);
  const [waiting, setBusy] = useState<string | null>(null);
  const busy = calculating ? 'calculate' : waiting;
  const [makingBankFile, setMakingBankFile] = useState(false);
  const [confirmLock, setConfirmLock] = useState(false);
  const [lockFailure, setLockFailure] = useState<ApiFailure | null>(null);
  const [confirmSend, setConfirmSend] = useState(false);
  const [sendFailure, setSendFailure] = useState<ApiFailure | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [reopening, setReopening] = useState(false);
  const [skipping, setSkipping] = useState(false);
  /** Counts "send for approval" refused because entries changed (T-0168): each refusal takes the focus (T-0184). */
  const [sendRefused, setSendRefused] = useState(0);
  const refusedRef = useRef<HTMLDivElement>(null);
  const sendRef = useRef<HTMLButtonElement>(null);
  /** The same for a sheet that is not confirmed (T-0149). */
  const [sheetRefused, setSheetRefused] = useState(0);
  /** Something may be paid twice; the number = how often the accepted list was another one by then. */
  const [twice, setTwice] = useState<number | null>(null);
  const monthLabel = useMonthLabel();
  useEffect(() => {
    if (sendRefused > 0) refusedRef.current?.focus();
  }, [sendRefused]);

  // Calculated again: the refusal is about the old numbers.
  useEffect(() => setSendRefused(0), [run.calculated_at]);

  const known = attendance.state.status === 'ready' ? attendance.state.data : null;
  const refusedLate = late?.step === 'refused' ? late : null;
  /** Refused, and the sheet is open: calculating again comes after confirming it. */
  const waitsForSheet = known ? known.state === 'OPEN' && (sheetRefused > 0 || refusedLate?.sheet === true) : sheetRefused > 0;

  /** The numbers were calculated from another sheet, or from another place. */
  function sheetChanged(at: 'send' | 'lock') {
    onChanged({ ...run, needs_recalculation: true }, null);
    onRefused(at, [], true);
  }

  async function askSend() {
    setSendFailure(null);
    setSheetRefused(0);
    if (known?.state === 'OPEN') {
      // It may have been confirmed in another tab or by somebody else since the page was opened.
      const now = await attendance.refresh();
      if (now?.state === 'OPEN') return setSheetRefused((n) => n + 1);
      if (now?.state === 'CHANGED') return sheetChanged('send');
    }
    // Somebody may have repaired it since: asked again before saying no.
    if (stops.items?.length && (await stops.refresh())?.length) return stops.refuse('send');
    setConfirmSend(true);
  }

  /** Somebody else calculated the run meanwhile: the page behind the dialog shows it as it is now. */
  async function rereadRun() {
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    if (fresh.ok) onChanged(fresh.data, null);
  }

  /** `acceptRepeats` = the mark of the list that was shown and found right. */
  async function send(acceptRepeats?: string) {
    setBusy('review');
    setSendFailure(null);
    const outcome = await callApi(() => payrollApi.review(client, run.id, acceptRepeats));
    setBusy(null);
    if (!outcome.ok) {
      if (isSendingStopped(outcome.failure)) {
        setConfirmSend(false);
        setTwice(null);
        await stops.refresh();
        stops.refuse('send');
        return false;
      }
      const sheet = sheetRefusalOf(outcome.failure);
      const repeats = twiceRefusalOf(outcome.failure);
      if (sheet || repeats) {
        setConfirmSend(false);
        // Never sent again by itself: another list is shown and asked about.
        setTwice((before) => (!repeats ? null : repeats === 'CHANGED' ? (before ?? 0) + 1 : 0));
        if (repeats === 'CHANGED') void rereadRun();
        if (sheet === 'CHANGED') sheetChanged('send');
        if (sheet) void attendance.refresh();
        if (sheet === 'NOT_CONFIRMED') setSheetRefused((n) => n + 1);
        return false;
      }
      const people = latePeopleOf(outcome.failure);
      if (!people && !outcome.failure.details.some((detail) => detail.field === 'run' && detail.code === 'ENTRIES_CHANGED')) {
        setSendFailure(outcome.failure);
        return false;
      }
      setConfirmSend(false);
      setTwice(null);
      onChanged({ ...run, needs_recalculation: true }, null);
      if (people) onRefused('send', people);
      else setSendRefused((n) => n + 1);
      return false;
    }
    setConfirmSend(false);
    setTwice(null);
    setSendRefused(0);
    onChanged(outcome.data, t('run.done.reviewed'));
    return false;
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
        await rereadRun();
        stops.refuse('lock');
        return false;
      }
      const refused = lockRefusalOf(outcome.failure);
      if (refused) {
        // The server put the run back to CALCULATED: close the dialog, say who and what to do next, and
        // show the run as it is now (read again; the page keeps its place, no full reload).
        setConfirmLock(false);
        onRefused('lock', refused, sheetRefusalOf(outcome.failure) === 'CHANGED');
        const fresh = await callApi(() => payrollApi.getRun(client, run.id));
        onChanged(fresh.ok ? fresh.data : { ...run, status: 'CALCULATED', approved_at: null, needs_recalculation: true }, null);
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

  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  /** Never sent, skipped or locked (T-0244 S9): those buttons are not offered, and one line says why. */
  const trial = isTrial(run);
  const buttons = [
    actions.includes('calculate') && mayManage && calculateHere ? (
      <Button key="calc" type="button" variant={run.status === 'DRAFT' || outdated ? 'default' : 'outline'} disabled={!!busy} onClick={onCalculate}>
        <CalculatorIcon aria-hidden="true" />
        {busy === 'calculate' ? t('run.calculating') : run.status === 'DRAFT' ? t('run.calculate') : t('run.recalculate')}
      </Button>
    ) : null,
    actions.includes('review') && mayManage && !outdated && !trial ? (
      <Button key="review" ref={sendRef} type="button" disabled={!!busy} onClick={() => void askSend()}>
        <SendIcon aria-hidden="true" />
        {t('run.review')}
      </Button>
    ) : null,
    actions.includes('lock') && permissions.can(PERMISSION.payrollRunLock) && !trial ? (
      <Button key="lock" type="button" disabled={!!busy} onClick={() => setConfirmLock(true)}>
        <LockIcon aria-hidden="true" />
        {t('run.lock')}
      </Button>
    ) : null,
    // A run that pays nobody has no payment step (T-0250 S1).
    actions.includes('payments') && !isNobodyToPay(run) && run.payment && run.payment.state !== 'NOT_TRACKED' && permissions.can(PERMISSION.payrollRunRead) ? (
      <Button key="payments" asChild>
        <Link href={PAYROLL_PATHS.payments(run.id)}>
          <BanknoteIcon aria-hidden="true" />
          {t('payments.open')}
        </Link>
      </Button>
    ) : null,
    // Nobody to hand a salary to, and a bank file would hold no employee (u866-7).
    actions.includes('handover') && !isNobodyToPay(run) && permissions.can(PERMISSION.payrollRunRead) && permissions.can(PERMISSION.payrollReportRead) ? (
      <Button key="handover" asChild variant="outline">
        <Link href={PAYROLL_PATHS.handover(run.id)}>
          <ClipboardListIcon aria-hidden="true" />
          {t('hs.title')}
        </Link>
      </Button>
    ) : null,
    actions.includes('wps') && !isNobodyToPay(run) && permissions.can(PERMISSION.payrollRunExport) ? (
      <Button key="wps" type="button" variant="outline" disabled={!!busy} onClick={() => setMakingBankFile(true)}>
        <DownloadIcon aria-hidden="true" />
        {t('run.wps')}
      </Button>
    ) : null,
    run.status === 'LOCKED' && permissions.can(PERMISSION.payrollRunReopen) ? (
      <Button key="reopen" type="button" variant="outline" disabled={!!busy} onClick={() => setReopening(true)}>
        <LockOpenIcon aria-hidden="true" />
        {t('reopen.button')}
      </Button>
    ) : null,
    run.calculated_at && permissions.can(PERMISSION.payrollRunExport) ? (
      <Suspense key="summaryPdf" fallback={null}>
        <SummaryPdfButton run={run} disabled={!!busy} />
      </Suspense>
    ) : null,
    mayManage && maySkip(run) && !trial ? (
      <Button key="skip" type="button" variant="outline" disabled={!!busy} onClick={() => setSkipping(true)}>
        <CalendarOffIcon aria-hidden="true" />
        {t('skip.button')}
      </Button>
    ) : null,
    mayManage && isDeletable(run) ? (
      <Button key="delete" type="button" variant="outline" disabled={!!busy} onClick={() => setDeleting(true)}>
        <Trash2Icon aria-hidden="true" />
        {t('drop.button')}
      </Button>
    ) : null,
  ].filter(Boolean);

  return (
    <section aria-label={t('run.actions')} className="mb-6 flex flex-col gap-3">
      <ReturnNotice run={run} returned={returned} mayManage={mayManage} />
      {/* Reopened and not sent since: the request on the run approved the version that was reopened. */}
      {reopenedSinceSent(run) ? null : <ApprovalProgress request={request} />}
      {run.status === 'REVIEWED' && !stuck && returned.kind !== 'rejected' && returned.kind !== 'loading' ? (
        <InlineMessage tone="info" role="status">
          {t('run.waitingApproval')}{' '}
          {run.approval_request_id ? (
            <Link href={`/requests/${run.approval_request_id}`} className="font-medium underline underline-offset-4">
              {t('run.openRequest')}
            </Link>
          ) : null}
        </InlineMessage>
      ) : null}
      {run.status === 'CALCULATED' && !outdated && !trial ? <p className="text-sm text-muted-foreground">{t('run.reviewHint')}</p> : null}
      {buttons.length > 0 ? <div className="flex flex-wrap gap-2">{buttons}</div> : null}
      {trial ? <p className="text-sm text-muted-foreground">{t('trial.whyNoSend')}</p> : null}
      {mayManage && isOpenRun(run) && wasSent(run) ? <p className="text-sm text-muted-foreground">{t('drop.whyNot')}</p> : null}
      {run.status === 'LOCKED' && run.payment && !isNobodyToPay(run) ? (
        <p className="text-sm text-muted-foreground">
          {t(run.payment.state === 'NOT_TRACKED' ? 'payments.notTracked' : run.payment.state === 'DONE' ? 'payments.dueEmpty' : run.payment.due.people === 0 ? 'payments.runDenied' : 'payments.runInfo')}
        </p>
      ) : null}
      {waitsForSheet ? <SheetNotConfirmed key={`${sheetRefused}-${refusedLate?.count ?? 0}`} run={run} at={refusedLate?.at ?? 'send'} attendance={known} /> : null}
      {late && !waitsForSheet ? <LateChangesPanel late={late} run={run} mayManage={mayManage} calculating={calculating} onCalculate={onCalculate} /> : null}
      {run.needs_recalculation && sendRefused > 0 && !late ? (
        <div
          key={sendRefused}
          ref={refusedRef}
          role="alert"
          tabIndex={-1}
          className="rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
        >
          <InlineMessage tone="danger">
            <p className="font-semibold">{t('send.refusedTitle')}</p>
            <p>{t('send.refused')}</p>
          </InlineMessage>
        </div>
      ) : null}
      <CalculateFailure failure={calculateFailure} />
      {makingBankFile ? (
        <Suspense fallback={null}>
          <BankFileDialog run={run} onClose={() => setMakingBankFile(false)} />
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
            navigate(PAYROLL_PATHS.runs, { replace: true });
          }}
          onRefused={() => void deletionRefused()}
        />
      ) : null}
      {confirmSend ? (
        <FormDialog
          title={t('send.title')}
          description={t('send.description')}
          saving={busy === 'review'}
          failure={isRunBusy(sendFailure) || trialRefusalOf(sendFailure) ? null : sendFailure}
          hasErrors={false}
          onClose={() => setConfirmSend(false)}
          onSubmit={() => send()}
          submitLabel={t('send.confirm')}
        >
          {isRunBusy(sendFailure) ? <RunBusy at="send" /> : null}
          <TrialRefusalMessage failure={sendFailure} run={run} />
          <dl className="grid grid-cols-2 gap-x-6 gap-y-3 text-sm">
            {[
              { label: t('col.entity'), value: entityName },
              { label: t('col.month'), value: monthLabel(run.month) },
              { label: t('totals.employees'), value: <span className="tabular-nums">{run.employee_count}</span> },
              { label: t('totals.net'), value: <Sar halalas={run.net_total} unit /> },
            ].map(({ label, value }) => (
              <div key={label}>
                <dt className="text-xs text-muted-foreground">{label}</dt>
                <dd className="font-semibold">{value}</dd>
              </div>
            ))}
          </dl>
          {run.warning_count > 0 ? (
            <>
              <InDoubt run={run} />
              <InlineMessage tone="warning">{t('run.openWarnings', { count: run.warning_count })}</InlineMessage>
            </>
          ) : null}
        </FormDialog>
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
            requestAnimationFrame(() => sendRef.current?.focus());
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
          </ul>
        </FormDialog>
      ) : null}
    </section>
  );
}

/** Not sent or not locked, because the attendance sheet of the month is open: what to do, in its order, and the way there (T-0149). */
function SheetNotConfirmed({ run, at, attendance }: { run: PayrollRun; at: 'send' | 'lock'; attendance: RunAttendance | null }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => box.current?.focus(), []);
  return (
    <div
      ref={box}
      role="alert"
      tabIndex={-1}
      className="rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
    >
      <InlineMessage tone="danger">
        <p className="font-semibold">{t(at === 'lock' ? 'lock.refusedTitle' : 'send.refusedTitle')}</p>
        <p>{t('send.sheetOpen', { month: monthLabel(run.month) })}</p>
        <ol className="my-1 list-decimal ps-5">
          {(['confirm', 'calculate', 'send'] as const).map((step) => (
            <li key={step}>{t(`send.sheetStep.${step}`)}</li>
          ))}
        </ol>
        <SheetLinks run={run} attendance={attendance} openOnly />
      </InlineMessage>
    </div>
  );
}

/** Before sending: by name, whose amount may be wrong. The other warnings are only counted. */
function InDoubt({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const { state } = useAllPayslips(run.id, run.calculated_at);
  if (state.status === 'loading') return <p role="status" className="text-sm text-muted-foreground">{t('money.checking')}</p>;
  if (state.status === 'failed') return <InlineMessage tone="warning" role="alert">{t('money.unknown')}</InlineMessage>;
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

// --- totals ----------------------------------------------------------------------------------------

function useComparison(run: PayrollRun) {
  const client = useApiClient();
  return useApiLoad<RunComparison>(
    () => payrollApi.comparison(client, run.id),
    [client, run.id, run.calculated_at],
  );
}

function RunTotals({ run, outdated }: { run: PayrollRun; /** Something changed after the calculation. */ outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const comparison = useComparison(run);
  const named = useApiLoad<RunColumns | null>(
    () => (run.calculated_at ? payrollApi.columns(client, run.id) : Promise.resolve({ data: null, response: new Response() })),
    [client, run.id, run.calculated_at],
  );
  if (!run.calculated_at) {
    return (
      <InlineMessage tone="info" role="status" className="mb-6">
        {t('run.notCalculated')}
      </InlineMessage>
    );
  }
  const previous = comparison.state.status === 'ready' ? comparison.state.data : null;
  // The server's sums by group (q563-1): salary and additions are never split here. Another run's columns split nothing.
  const split = named.state.status === 'ready' ? runGroupTotals(named.state.data, run.id) : null;
  const sar = (halalas: number) => <Sar halalas={halalas} unit />;
  // The two tiles of the split keep their places while the columns load (q563-2): nothing moves when they come.
  const splitting = !split && named.state.status === 'loading';
  const waiting = (
    <>
      <span className="block h-7 w-24 animate-pulse rounded-input bg-muted motion-reduce:animate-none" aria-hidden="true" />
      <span className="sr-only">{t('totals.splitLoading')}</span>
    </>
  );
  // What a payroll officer checks first (T-0235); without the split, the earnings stay one figure over both places.
  const main: Array<{ key: string; label: string; value: ReactNode; wide?: boolean }> = [
    ...(split || splitting
      ? [
          { key: 'salaries', label: t('totals.salaries'), value: split ? sar(split.fixed_pay) : waiting },
          { key: 'additions', label: t('totals.additions'), value: split ? sar(split.additions) : waiting },
        ]
      : [{ key: 'gross', label: t('totals.gross'), value: sar(run.gross_total), wide: true }]),
    // With the groups every figure comes from the same answer, so the four always belong together.
    { key: 'deductions', label: t('totals.deductions'), value: sar(split ? split.deductions : run.deduction_total) },
    { key: 'net', label: t('totals.net'), value: sar(split ? split.net : run.net_total) },
  ];
  const more: Array<{ key: string; label: string; value: ReactNode }> = [
    { key: 'employees', label: t('totals.employees'), value: <span className="tabular-nums">{run.employee_count}</span> },
    // Said while the split loads too, so this line does not move either.
    ...(split || splitting ? [{ key: 'gross', label: t('totals.gross'), value: sar(split ? split.gross : run.gross_total) }] : []),
    { key: 'employer', label: t('totals.employer'), value: sar(split ? split.employer : run.employer_contribution_total) },
  ];
  return (
    <section aria-label={t('totals.label')} className="mb-6">
      {outdated ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          {t('totals.old')}
        </InlineMessage>
      ) : null}
      <dl className={cn('grid grid-cols-2 gap-3 md:grid-cols-4', outdated && 'text-muted-foreground')}>
        {main.map((tile) => (
          <div key={tile.key} data-tile={tile.key} className={cn('rounded-card border border-border bg-card p-3', tile.wide && 'col-span-2')}>
            <dt className="text-xs text-muted-foreground">{tile.label}</dt>
            <dd className={cn('mt-1 text-lg font-semibold', tile.key === 'net' && !outdated && 'text-primary')}>{tile.value}</dd>
          </div>
        ))}
      </dl>
      <dl className={cn('mt-2 flex flex-wrap gap-x-6 gap-y-1 text-sm', outdated && 'text-muted-foreground')}>
        {more.map((tile) => (
          <div key={tile.key} data-tile={tile.key} className="flex items-baseline gap-1.5">
            <dt className="text-muted-foreground">{tile.label}:</dt>
            <dd className="font-medium">{tile.value}</dd>
          </div>
        ))}
      </dl>
      {previous ? (
        <p className="mt-2 text-sm text-muted-foreground" role="status">
          {t(comparedItems(previous) ? 'totals.vsPrevious' : previous.previous_run_id ? 'totals.emptyPrevious' : 'totals.noPrevious', {
            month: monthLabel(previous.previous_month),
          })}{' '}
          {comparedItems(previous) ? (
            <span className={previous.net_difference === 0 ? '' : 'font-semibold text-foreground'}>
              <Sar halalas={previous.net_difference} signed unit />
            </span>
          ) : null}
        </p>
      ) : comparison.state.status === 'failed' && comparison.state.failure.kind !== 'denied' ? (
        // A failure is said with a way to try again, never an empty place (walk 10, s5).
        <p className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground" role="status">
          {t('totals.compareFailed')}
          <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={comparison.reload}>
            {t('totals.compareAgain')}
          </Button>
        </p>
      ) : null}
    </section>
  );
}

// --- the table per employee --------------------------------------------------------------------------

/** Every payslip of the run as it is stored now, page by page (200 each), while somebody `wants` it. */
async function readPayslips(client: ApiClient, runId: string, wants: () => boolean = () => true) {
  const payslips: Payslip[] = [];
  const people = new Map<string, PayslipEmployee>();
  let cursor: string | undefined;
  for (;;) {
    const outcome = await callApi(() => payrollApi.listPayslips(client, runId, { cursor, limit: PAYROLL_MAX_PAGE }));
    if (!outcome.ok) return outcome;
    payslips.push(...outcome.data.items);
    for (const person of outcome.data.employees ?? []) people.set(person.employee_id, person);
    cursor = outcome.data.page.next_cursor ?? undefined;
    if (!outcome.data.page.has_more || !cursor || !wants()) return { ok: true as const, data: { payslips, people } };
  }
}

/**
 * Every payslip of the run (pages of 200), so filters and totals cover the whole run. After a
 * recalculation the old ones stay until the new ones are read; `calculatedAt` says which they are.
 */
function useAllPayslips(runId: string, calculatedAt: string | null) {
  const client = useApiClient();
  const [state, setState] = useState<LoadState<{ payslips: Payslip[]; people: Map<string, PayslipEmployee>; calculatedAt: string }>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!calculatedAt) return;
    let active = true;
    setState((prev) => (prev.status === 'ready' ? prev : { status: 'loading' }));
    void (async () => {
      const outcome = await readPayslips(client, runId, () => active);
      if (!active) return;
      setState(outcome.ok ? { status: 'ready', data: { ...outcome.data, calculatedAt } } : { status: 'failed', failure: outcome.failure });
    })();
    return () => {
      active = false;
    };
  }, [client, runId, calculatedAt, attempt]);
  return { state, reload: () => setAttempt((n) => n + 1) };
}

/** The employees of the run and, from their rows, the dialog that adds to one of them (T-0197). */
function EmployeesSection({
  month,
  changedEntries,
  chosen,
  onChosen,
}: {
  month: RunMonth;
  changedEntries: readonly ChangedEntry[];
  chosen: Chosen;
  onChosen: (next: Chosen) => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { run, entries, items, editable } = month;
  const [adding, setAdding] = useState<{ kind: EntryKind; employeeId: string; name: string } | null>(null);
  const [addingMany, setAddingMany] = useState<EntryKind | null>(null);
  const picking: Picking = { chosen, onChosen, onAddMany: editable ? setAddingMany : null };
  const [showing, setShowing] = useState<{ kind: EntryKind; employeeId: string; name: string } | null>(null);
  const onShow: ShowFor = (employeeId, name) => (kind) => setShowing({ kind, employeeId, name });
  const onAdd = editable ? (employeeId: string, name: string) => (kind: EntryKind) => setAdding({ kind, employeeId, name }) : null;
  return (
    <>
      {editable ? <p className="mb-4 text-sm">{t('row.hint')}</p> : null}
      {entries.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          <p>{t('row.entriesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={entries.reload}>
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {run.calculated_at ? (
        <EmployeesTable month={month} changedEntries={changedEntries} onShow={onShow} onAdd={onAdd} picking={picking} />
      ) : (
        <DraftTable month={month} onShow={onShow} onAdd={onAdd} picking={picking} />
      )}
      {showing ? (
        <CellEntriesDialog
          {...showing}
          run={run}
          items={items}
          isNew={month.isNew}
          editable={editable}
          onClose={() => setShowing(null)}
          onEdited={month.onEdited}
          onDeleted={month.onDeleted}
          onFilesClosed={month.onFilesClosed}
          onRefused={month.onStale}
          onStale={month.onEntryStale}
        />
      ) : null}
      {adding ? (
        <EntryDialog
          run={run}
          employeeId={adding.employeeId}
          existing={items}
          initialKind={adding.kind}
          fixedKind
          source="TABLE_CELL"
          title={(kind) => t(`row.title.${kind}`, { name: adding.name })}
          description={t(run.status === 'DRAFT' ? 'row.entersDraft' : 'row.entersCalculated', { month: monthLabel(run.month) })}
          submitLabel={(kind) => t(`add.save.${kind}`)}
          onClose={(unsure) => {
            setAdding(null);
            if (unsure) {
              entries.reload();
              month.onStale();
            }
          }}
          onRefused={(refusal) => (refusal === 'closed' ? month.onStale() : undefined)}
          onSaved={(entry, now) => {
            setAdding(null);
            month.onSaved(entry, now);
          }}
        />
      ) : null}
      {addingMany ? (
        <EntryDialog
          run={run}
          people={chosen}
          existing={items}
          initialKind={addingMany}
          fixedKind
          title={(kind) => t(`many.title.${kind}`, { count: chosen.size })}
          description={t(run.status === 'DRAFT' ? 'row.entersDraft' : 'row.entersCalculated', { month: monthLabel(run.month) })}
          submitLabel={(kind) => t(`add.save.${kind}`)}
          onClose={(unsure) => {
            setAddingMany(null);
            if (unsure) {
              entries.reload();
              month.onStale();
            }
          }}
          onRefused={(refusal) => (refusal === 'closed' ? month.onStale() : undefined)}
          onSavedMany={(added) => {
            setAddingMany(null);
            month.onSavedMany(added);
          }}
        />
      ) : null}
    </>
  );
}

/** The ticked employees, as both tables use them. */
interface Picking {
  chosen: Chosen;
  onChosen: (next: Chosen) => void;
  onAddMany: ((kind: EntryKind) => void) | null;
}

type Person = { id: string; name: string };

/** Ticks or unticks people; the ones the search hides keep their tick. */
function withPeople(chosen: Chosen, people: readonly Person[], on: boolean): Chosen {
  const next = new Map(chosen);
  for (const { id, name } of people) {
    if (on) next.set(id, name);
    else next.delete(id);
  }
  return next;
}

/** The head of the employee column: its name and the box for everybody shown. */
function PickAll({ shown, picking, children }: { shown: readonly Person[]; picking: Picking; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const ticked = shown.filter(({ id }) => picking.chosen.has(id)).length;
  return (
    <span className="flex items-center gap-1">
      <PickBox
        label={t('pick.all', { n: shown.length })}
        checked={shown.length > 0 && ticked === shown.length}
        some={ticked > 0}
        onChange={(on) => picking.onChosen(withPeople(picking.chosen, shown, on))}
      />
      {children ?? t('col.employee')}
    </span>
  );
}

/** The box and the name in the first cell of a row. */
function PickOne({ person, picking, children }: { person: Person; picking: Picking; children: ReactNode }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="flex items-start gap-1">
      <PickBox
        label={t('pick.one', { name: person.name })}
        checked={picking.chosen.has(person.id)}
        onChange={(on) => picking.onChosen(withPeople(picking.chosen, [person], on))}
      />
      <div>{children}</div>
    </div>
  );
}

/** The name in a row opens the employee's panel; the payslip and the file are linked there. */
function PersonButton({ name, onOpen, id }: { name: string; onOpen: () => void; /** For the row's ⋮, which takes the name as its description. */ id?: string }) {
  return (
    <button
      id={id}
      type="button"
      aria-haspopup="dialog"
      className="cursor-pointer rounded-input text-start font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring max-md:min-h-11"
      onClick={onOpen}
    >
      {name}
    </button>
  );
}

/** What the panel needs of the run and its entries. */
const panelMonth = ({ run, items, isNew, editable, onEdited, onDeleted, onFilesClosed, onStale, onEntryStale }: RunMonth) => ({
  run, items, isNew, editable, onEdited, onDeleted, onFilesClosed, onRefused: onStale, onStale: onEntryStale,
});

const hiddenOf = (chosen: Chosen, shown: readonly Person[]) => chosen.size - shown.filter(({ id }) => chosen.has(id)).length;

type ShowFor = (employeeId: string, name: string) => (kind: EntryKind) => void;
type AddFor = ShowFor | null;

/**
 * Before the first calculation there are no salaries, but the month can be filled in: the active
 * employees of the legal entity with what was entered for each. Who is paid is decided by the server.
 */
function DraftTable({
  month,
  onShow,
  onAdd,
  picking,
}: {
  month: RunMonth;
  onShow: ShowFor;
  onAdd: AddFor;
  picking: Picking;
}) {
  const { t } = usePayrollTranslation();
  const { run, items } = month;
  const [panel, setPanel] = useState<Person | null>(null);
  const directory = useEmployeeDirectory({ activeOnly: true });
  const pick = usePick();
  const lineLabel = useLineLabel();
  const wide = useIsWide();
  const [query, setQuery] = useState('');
  const state = directory.people.state;
  if (state.status === 'loading') return <LoadingState lines={6} />;
  const people = directory.list.filter((employee) => employee.legal_entity_id === run.legal_entity_id);
  if (!onAdd || state.status === 'failed' || people.length === 0) {
    return <EmptyState icon={CalculatorIcon} title={t('table.notCalculatedTitle')} description={t('table.notCalculated')} />;
  }
  const changes = uncalculatedChanges(items, [], null);
  const needle = query.trim().toLowerCase();
  const rows = people
    .map((employee) => ({ employee, name: pick(employee.full_name_ar, employee.full_name_en) }))
    .filter(({ employee, name }) => name.toLowerCase().includes(needle) || employee.employee_code.toLowerCase().includes(needle));
  const shown = rows.map(({ employee, name }) => ({ id: employee.id, name }));
  return (
    <>
      <Field label={t('table.search')} className="mb-4 max-w-80">
        {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
      </Field>
      {directory.truncated ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          {t('row.truncated', { n: directory.list.length })}
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.emptyDraft')} />
      ) : (
        <TableRegion label={t('row.draftCaption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('row.draftCaption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}><PickAll shown={shown} picking={picking} /></th>
                {wide ? ENTRY_KINDS.map((kind) => <th key={kind} scope="col" className={thClasses}>{t(`row.column.${kind}`)}</th>) : null}
              </tr>
            </thead>
            <tbody>
              {rows.map(({ employee, name }) => (
                <tr key={employee.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>
                    <PickOne person={{ id: employee.id, name }} picking={picking}>
                      <PersonButton name={name} onOpen={() => setPanel({ id: employee.id, name })} />
                      <span className="block text-xs font-normal text-muted-foreground">
                        <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
                      </span>
                    </PickOne>
                    {wide ? null : <PhoneEntries changes={changes} employeeId={employee.id} name={name} onShow={onShow(employee.id, name)} onAdd={onAdd(employee.id, name)} />}
                  </th>
                  {wide
                    ? ENTRY_KINDS.map((kind) => (
                        <td key={kind} className={tdClasses}>
                          <div className="flex flex-col items-start gap-1.5">
                            <EntryMarks changes={changes} employeeId={employee.id} name={name} kind={kind} onShow={onShow(employee.id, name)} editable />
                            <AddEntryButton kind={kind} name={name} onAdd={onAdd(employee.id, name)} />
                          </div>
                        </td>
                      ))
                    : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <SelectionBar
        chosen={picking.chosen}
        hidden={hiddenOf(picking.chosen, shown)}
        onClear={() => picking.onChosen(new Map())}
        onAdd={picking.onAddMany}
      />
      {panel ? (
        <EmployeePayPanel
          {...panelMonth(month)}
          employeeId={panel.id}
          name={panel.name}
          code={directory.byId.get(panel.id)?.employee_code ?? ''}
          about=""
          payslip={null}
          changes={changes}
          lineLabel={lineLabel}
          onAdd={onAdd(panel.id, panel.name)}
          onClose={() => setPanel(null)}
        />
      ) : null}
    </>
  );
}

/** An item column beside its total: quieter, and marked off by a line. */
const itemClasses = cn(moneyClasses, 'border-s border-border font-normal text-muted-foreground');

function EmployeesTable({
  month,
  changedEntries,
  onShow,
  onAdd,
  picking: { chosen, onChosen, onAddMany },
}: {
  month: RunMonth;
  changedEntries: readonly ChangedEntry[];
  onShow: ShowFor;
  onAdd: AddFor;
  picking: Picking;
}) {
  const { t, i18n } = usePayrollTranslation();
  const { run, items: entered, changed } = month;
  const [panel, setPanel] = useState<Person | null>(null);
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const payslips = useAllPayslips(run.id, run.calculated_at);
  const comparison = useComparison(run);
  const client = useApiClient();
  // The order and the printed names of the items; the amounts come from the payslips themselves.
  const named = useApiLoad(() => payrollApi.columns(client, run.id), [client, run.id, run.calculated_at]);
  const printed = named.state.status === 'ready' ? named.state.data.columns : [];
  // The server's groups and sums (T-0235 slice 2 server); the columns of another run say nothing about this one.
  const grouping = named.state.status === 'ready' && named.state.data.run_id === run.id ? named.state.data : null;
  const runSums = runGroupTotals(grouping, run.id);
  const rowSums = rowGroupTotals(grouping);
  const itemGroups: ItemGroups = new Map(printed.map((column) => [itemKey(column), column.group]));
  const lineLabel = useLineLabel(printed);
  const wide = useIsWide();
  const [opened, setOpened] = useState<Record<ItemGroup, boolean>>({ allowances: false, deductions: false });
  const [query, setQuery] = useState('');
  const idSearch = useIdSearch(query, run.legal_entity_id);
  const [changedOnly, setChangedOnly] = useState(false);
  const [warningsOnly, setWarningsOnly] = useState(false);
  const [moneyOnly, setMoneyOnly] = useState(false);
  const [wanted, setWanted] = useState<Filters>({});
  const { view, change: setView } = useTableView();
  /** The amount whose parts are open; `person` null = the total of those shown. */
  const [parts, setParts] = useState<{ person: Person | null; column: string; label: string } | null>(null);
  const print = usePayslipPrint(run);
  const tableRef = useReturnToRow(run.id, payslips.state.status === 'ready');

  if (payslips.state.status === 'loading') return <LoadingState lines={8} />;
  if (payslips.state.status === 'failed') return <ApiFailureState failure={payslips.state.failure} onRetry={payslips.reload} />;

  const all = payslips.state.data.payslips;
  // Beside the payslips on screen: after a recalculation both change together.
  const changes = uncalculatedChanges(entered, changedEntries, payslips.state.data.calculatedAt, run.needs_recalculation);

  const compared = comparedItems(comparison.state.status === 'ready' ? comparison.state.data : null);
  const diffs = comparisonByEmployee(compared);
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const people = payslips.state.data.people;
  const factOf = (id: string, fact: RowFact) => factText(people.get(id), fact, pick, t);
  const dayCount = ({ work_days: days }: Payslip) => (days ? paidDaysText(t, days, true) : null);
  const daysOf = ({ work_days: days }: Payslip) => (days ? paidDaysText(t, days) : null);
  // A server without the facts: no empty columns and nothing to choose.
  const offered = ROW_FACTS.filter((fact) => (fact === 'workDays' ? all.some((payslip) => payslip.work_days) : people.size > 0));
  const options = people.size > 0
    ? (Object.fromEntries(
        FILTER_FACTS.map((fact) => [
          fact,
          filterOptions(
            all.map(({ employee_id: id }) => people.get(id)),
            fact,
            (person) => factText(person, fact, pick, t),
            { notRecorded: t('view.notRecorded'), nonSaudi: t('view.nonSaudi') },
            i18n.language,
          ),
        ]),
      ) as Record<FilterFact, FilterOption[]>)
    : null;
  const filters = options ? validFilters(wanted, options) : {};
  /** People whose amount may be wrong, not only incomplete. */
  const inDoubt = all.filter((payslip) => moneyWarnings(payslip).length > 0).length;
  const needle = query.trim().toLowerCase();
  /** Found by national ID or iqama number; null while the server is asked, or when the search is no such number. */
  const byIdNumber = idSearch.asked && idSearch.state.status === 'ready' ? idSearch.state.data : null;
  const matching = all
    .map((payslip) => ({
      payslip,
      columns: payslipColumns(payslip),
      amounts: itemAmounts(payslip),
      sums: rowSums.get(payslip.employee_id),
      diff: diffs.get(payslip.employee_id),
      name: nameOf(payslip.employee_id),
    }))
    .filter(({ payslip, diff, name }) => {
      if (changedOnly && !isChanged(diff)) return false;
      if (warningsOnly && payslip.warnings.length === 0) return false;
      if (moneyOnly && moneyWarnings(payslip).length === 0) return false;
      if (!passes(people.get(payslip.employee_id), filters)) return false;
      const texts = [name, payslip.employee_code, factOf(payslip.employee_id, 'department'), factOf(payslip.employee_id, 'jobTitle')];
      if (needle && !texts.some((text) => text?.toLowerCase().includes(needle)) && !byIdNumber?.has(payslip.employee_id)) return false;
      return true;
    });
  const items = itemColumns(all, printed);
  const offeredIds = offeredColumns(offered, items);
  // Every item of the run with a name of its own; two items with one name never look like one column.
  const everyItem = groupedItems(all, printed);
  const listed = [...everyItem.earnings, ...everyItem.deductions];
  const itemLabels = new Map(distinctLabels(listed.map((item) => lineLabel(item))).map((label, index) => [itemKey(listed[index]!), label]));
  const labelOf = (id: ColumnId) => (isItemColumn(id) ? itemLabels.get(id) ?? '' : t(isFactColumn(id) ? `facts.${id}` : `col.${id}`));
  // The grouped table of a wide screen: every item a column, under its band (T-0235). A phone shows the standard columns.
  const grouped = wide && view.layout === 'grouped';
  // Null while last month is not known: its column keeps its place until the comparison says there is none.
  const previous = comparison.state.status === 'ready' ? compared !== undefined : null;
  const extras = extraOffered(offered, previous);
  const added = view.extra.filter((id) => extras.includes(id));
  // The salary and the additions get a band each only when the server sent the groups and the sums of the rows.
  const split = rowSums.size > 0 ? everyItem.split : null;
  const bands = grouped
    ? groupedColumns({ ...everyItem, split }, { facts: added.filter(isFactColumn), payment: offered.includes('payment'), diff: added.includes('diff') })
    : [];
  const bandStarts = new Set(bands.map(({ columns }) => columns[0]));
  const visible = grouped ? bands.flatMap(({ columns }) => columns) : (wide ? view.columns : DEFAULT_VIEW.columns).filter((id) => offeredIds.includes(id));
  const factColumns = visible.filter(isFactColumn);
  const missing = wide && !grouped ? view.columns.filter((id) => isItemColumn(id) && !offeredIds.includes(id)).length : 0;
  const valueOf = (by: SortBy) => ({ payslip, columns, amounts, sums, diff, name }: (typeof matching)[number]) => {
    if (by === 'employee') return name;
    if (by === 'workDays') return payslip.work_days?.days_paid ?? null;
    if (isFactColumn(by)) return factOf(payslip.employee_id, by);
    if (by === 'diff') return diff && diff.change !== 'NEW' ? diff.net_difference : null;
    if (isTotalColumn(by)) return totalAmount(by, payslip, sums) ?? null;
    return isItemColumn(by) ? amounts.get(by) ?? null : columns[by];
  };
  // Never sorted by a column that is not on screen.
  const sort = view.sort && (view.sort.by === 'employee' || (wide ? visible : offeredIds).includes(view.sort.by)) ? view.sort : null;
  const rows = sort ? sorted(matching, sort.down, valueOf(sort.by), i18n.language) : matching;
  const onSort = (next: typeof sort) => setView({ ...view, sort: next });
  const partial = rows.length < all.length;
  const clearAll = () => {
    setQuery('');
    setChangedOnly(false);
    setWarningsOnly(false);
    setWanted({});
  };
  const shown = rows.map(({ payslip, name }) => ({ id: payslip.employee_id, name }));
  const inPanel = all.find((payslip) => payslip.employee_id === panel?.id) ?? null;
  const picking: Picking = {
    chosen,
    onAddMany,
    onChosen: (next) => {
      // The last answer was about another selection.
      if (print.scope === 'chosen') print.reset();
      onChosen(next);
    },
  };
  // By employee number, whatever the order of the ticks or of the table is.
  const printable = all.map((payslip) => payslip.employee_id).filter((id) => chosen.has(id));
  /** Ticked before the calculation, which then made no payslip for them (q452-3). */
  const without = [...chosen].filter(([id]) => !printable.includes(id)).map(([, name]) => name);
  const sum = (pickColumn: (c: (typeof rows)[number]['columns']) => number) => rows.reduce((total, row) => total + pickColumn(row.columns), 0);
  const caption = t('table.caption');
  const carriedLists = all.map(carriedOf).filter((lines) => lines.length > 0);
  const carriedCount = carriedLists.length;
  const carriedSum = carriedLists.reduce((total, lines) => total + carriedTotal(lines), 0);
  const notPriced = notPricedInRun(all);
  /** Notes of the calculation about the whole run, each said once. */
  const runNotes = (['NO_ATTENDANCE_RECORDED', 'ATTENDANCE_SOURCE_CHANGED'] as const).filter((code) => all.some((payslip) => payslip.warnings.includes(code)));
  /** The item columns shown beside a total: none while it is closed, and never on a phone. */
  const shownItems = (group: ItemGroup) => {
    if (!wide || grouped || !opened[group]) return [];
    const labels = distinctLabels(items[group].map((item) => lineLabel(item)));
    // An item that is a column of its own is not shown twice.
    return items[group].map((item, index) => ({ key: itemKey(item), label: labels[index]! })).filter(({ key }) => !visible.some((id) => id === key));
  };
  const open = { allowances: shownItems('allowances'), deductions: shownItems('deductions') };
  const anyOpen = open.allowances.length > 0 || open.deductions.length > 0;
  /** Every column on screen in its order, the opened items after their total. */
  const onScreen = visible.flatMap((id): ColumnId[] => (id === 'allowances' || id === 'deductions' ? [id, ...open[id].map(({ key }) => key).filter(isItemColumn)] : [id]));
  const amountOf = (person: Person | null, column: string, label: string, halalas: number, signed = false) => (
    <AmountButton halalas={halalas} signed={signed} about={[label, person ? person.name : t('amount.ofShown')].join(t('common.comma'))} onOpen={() => setParts({ person, column, label })} />
  );
  const partsOf = parts?.person ? all.find((payslip) => payslip.employee_id === parts.person?.id) : undefined;
  const sumItem = (key: string) => rows.reduce((total, row) => total + (row.amounts.get(key) ?? 0), 0);
  /**
   * A total of the last row: the whole run is the server's own sum; for a part of it, the server's amounts of the rows
   * on screen added up (whole halalas). Unknown when any row's amount is.
   */
  const shownTotal = (id: TotalColumn): number | undefined => {
    if (!partial && runSums) return groupTotal(id, runSums);
    let total = 0;
    for (const row of rows) {
      const amount = totalAmount(id, row.payslip, row.sums);
      if (amount === undefined) return undefined;
      total += amount;
    }
    return total;
  };
  // With many columns the table scrolls sideways: the employee stays in view.
  const scrolls = grouped || anyOpen || visible.some((id) => isFactColumn(id) || isItemColumn(id));
  /** A band starts with a line, so the eye finds where the deductions begin. */
  const edge = (id: ColumnId) => (bandStarts.has(id) ? 'border-s border-border' : '');
  const pinned = scrolls ? 'sticky start-0 z-10 border-e border-border' : '';

  const sortable = (by: SortBy, label: string) => (wide ? <SortButton by={by} sort={sort} onSort={onSort}>{label}</SortButton> : label);
  const isGroup = (id: ColumnId): id is ItemGroup => id === 'allowances' || id === 'deductions';
  const head = (id: ColumnId) => {
    if (grouped && !isFactColumn(id)) {
      // The band above says what the item belongs to; a total is set off from its items.
      return (
        <th key={id} scope="col" aria-sort={ariaSort(sort, id)} className={cn(moneyClasses, edge(id), isTotalColumn(id) && 'bg-accent text-foreground')}>
          {sortable(id, labelOf(id))}
        </th>
      );
    }
    if (isItemColumn(id)) {
      return (
        <th key={id} scope="col" aria-sort={ariaSort(sort, id)} className={itemClasses}>
          <span className="block text-xs">{t(`table.itemOf.${id.startsWith('EARNING') ? 'allowances' : 'deductions'}`)}</span> {sortable(id, labelOf(id))}
        </th>
      );
    }
    if (!isGroup(id)) {
      return (
        <th key={id} scope="col" aria-sort={ariaSort(sort, id)} className={cn(isFactColumn(id) ? thClasses : moneyClasses, edge(id))}>
          {sortable(id, labelOf(id))}
        </th>
      );
    }
    return (
      <Fragment key={id}>
        <th scope="col" aria-sort={ariaSort(sort, id)} className={moneyClasses}>
          <span className="inline-flex items-center">
            {sortable(id, labelOf(id))}
            {wide && items[id].length > 0 ? (
              <button
                type="button"
                aria-expanded={opened[id]}
                aria-label={`${labelOf(id)} ${t('table.byItem')}`}
                onClick={() => setOpened((prev) => ({ ...prev, [id]: !prev[id] }))}
                className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-input outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              >
                <ChevronDownIcon className={cn('size-4', opened[id] && 'rotate-180')} aria-hidden="true" />
              </button>
            ) : null}
          </span>
        </th>
        {open[id].map((item) => (
          <th key={item.key} scope="col" className={itemClasses}>
            <span className="sr-only">{t(`table.itemOf.${id}`)}</span> {item.label}
          </th>
        ))}
      </Fragment>
    );
  };
  /** The last row: exact sums, in halalas, of the rows on screen. */
  const totalCells = (id: ColumnId) => {
    if (isFactColumn(id) || id === 'diff') return <td key={id} className={cn(tdClasses, edge(id))} />;
    if (grouped && isItemColumn(id)) return <td key={id} className={cn(moneyClasses, edge(id))}>{amountOf(null, id, labelOf(id), sumItem(id))}</td>;
    if (isItemColumn(id)) return <td key={id} className={itemClasses}>{amountOf(null, id, labelOf(id), sumItem(id))}</td>;
    if (isTotalColumn(id)) {
      const amount = shownTotal(id);
      return <td key={id} className={cn(moneyClasses, edge(id), 'bg-accent')}>{amount === undefined ? '—' : amountOf(null, id, labelOf(id), amount)}</td>;
    }
    return (
      <Fragment key={id}>
        <td className={cn(moneyClasses, edge(id))}>{amountOf(null, id, labelOf(id), sum((c) => c[id]))}</td>
        {isGroup(id) ? open[id].map((item) => <td key={item.key} className={itemClasses}>{amountOf(null, item.key, item.label, sumItem(item.key))}</td>) : null}
      </Fragment>
    );
  };

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <Field label={t(idSearch.may ? 'wide.searchWithId' : people.size > 0 ? 'facts.search' : 'table.search')} className="w-60 max-md:w-full">
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <CheckboxField name="changed" label={t('table.changedOnly')} checked={changedOnly} onChange={setChangedOnly} />
        <CheckboxField name="warnings" label={t('table.warningsOnly')} checked={warningsOnly} onChange={setWarningsOnly} />
        {moneyOnly || inDoubt > 0 ? (
          <CheckboxField name="money" label={t('money.only', { n: inDoubt })} checked={moneyOnly} onChange={setMoneyOnly} />
        ) : null}
        <TableTools
          wide={wide}
          view={{ ...view, sort }}
          offered={offeredIds}
          extraOffered={extras}
          labelOf={labelOf}
          onView={setView}
          filters={filters}
          options={options}
          onFilters={setWanted}
        />
      </div>
      <RunTableActions
        run={run}
        calculatedAt={payslips.state.data.calculatedAt}
        shown={shown.map(({ id }) => id)}
        shownByCode={matching.map(({ payslip }) => payslip.employee_id)}
        all={all.map((payslip) => payslip.employee_id)}
        columns={onScreen}
        print={print}
        outdated={changed}
        nameOf={nameOf}
        onStale={month.onStale}
      />
      {idSearch.asked && idSearch.state.status !== 'ready' ? (
        <p role="status" className={cn('mb-2 text-sm', idSearch.state.status === 'failed' ? 'text-warning-fg' : 'text-muted-foreground')}>
          {t(idSearch.state.status === 'failed' ? 'wide.idFailed' : 'wide.idSearching')}
        </p>
      ) : null}
      {missing > 0 ? <p className="mb-2 text-sm text-muted-foreground">{t('view.missing', { count: missing })}</p> : null}
      {carriedCount > 0 ? (
        <InlineMessage tone="info" className="mb-2">
          {t('carried.runSummary', { count: carriedCount })} <Sar halalas={carriedSum} unit />
        </InlineMessage>
      ) : null}
      {notPriced ? (
        <InlineMessage tone="warning" className="mb-2">
          {/* Once sent, "review it before sending" is no longer true (T-0231 s2). */}
          {t(isOpenRun(run) ? 'run.notPriced' : 'run.notPricedSent', { employees: notPriced.employees, items: notPricedText(t, notPriced) })}
        </InlineMessage>
      ) : null}
      {runNotes.map((code) => (
        <InlineMessage key={code} tone="warning" role="status" className="mb-2">
          {t(`warning.${code}`)}
        </InlineMessage>
      ))}
      {wide && rows.length > 0 ? (
        <p className="mb-2 text-sm text-muted-foreground">{t(grouped ? 'wide.hint' : 'table.openHint')}</p>
      ) : null}
      {(anyOpen || grouped) && named.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          <p>{t('table.namesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={named.reload}>
            {t('table.namesRetry')}
          </Button>
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState
          icon={UsersIcon}
          title={t('table.emptyTitle')}
          description={t('table.empty')}
          action={partial ? <Button type="button" variant="outline" className="max-md:h-11" onClick={clearAll}>{t('view.clear')}</Button> : undefined}
        />
      ) : (
        <RunTableRegion label={caption} bounded={grouped}>
          {/* Long heads wrap: with entries in the cells the last column must still be in view at 1280 px. */}
          <table ref={tableRef} className="w-full text-sm [&_td]:px-2 [&_th]:px-2 [&_thead_th]:align-middle [&_thead_th]:whitespace-normal">
            <caption className="sr-only">{caption}</caption>
            {grouped ? (
              <>
                <colgroup>
                  <col />
                </colgroup>
                {bands.map(({ band, columns }) => (
                  <colgroup key={band} span={columns.length} />
                ))}
              </>
            ) : null}
            {/* Grouped: both head rows stay on top of a long run; above the pinned employee column of the body. */}
            <thead className={cn('bg-muted text-muted-foreground', grouped && 'sticky top-0 z-20')}>
              {grouped ? (
                <tr data-bands="">
                  <th scope="col" rowSpan={2} aria-sort={ariaSort(sort, 'employee')} className={cn(thClasses, pinned, 'bg-muted align-bottom')}>
                    <PickAll shown={shown} picking={picking}>{sortable('employee', t('col.employee'))}</PickAll>
                  </th>
                  {bands.map(({ band, columns }) => (
                    <th key={band} scope="colgroup" colSpan={columns.length} className={cn(thClasses, 'border-s border-border text-center font-semibold text-foreground')}>
                      {t(`wide.band.${band}`)}
                    </th>
                  ))}
                </tr>
              ) : null}
              <tr className={grouped ? 'border-t border-border' : undefined}>
                {grouped ? null : (
                  <th scope="col" aria-sort={ariaSort(sort, 'employee')} className={cn(thClasses, pinned, scrolls && 'bg-muted')}>
                    <PickAll shown={shown} picking={picking}>{sortable('employee', t('col.employee'))}</PickAll>
                  </th>
                )}
                {visible.map(head)}
              </tr>
            </thead>
            <tbody>
              {rows.map(({ payslip, columns, amounts, sums, diff, name }) => {
                const highlighted = isChanged(diff);
                const person = { id: payslip.employee_id, name };
                const itemCell = (key: string, label: string) => {
                  const amount = amounts.get(key);
                  return (
                    <td key={key} className={itemClasses}>
                      {amount === undefined ? '—' : amountOf(person, key, label, amount)}
                    </td>
                  );
                };
                const add = onAdd?.(payslip.employee_id, name) ?? null;
                /** Job and department under the name, as long as they are not columns. */
                const under = (['jobTitle', 'department'] as const)
                  .flatMap((fact) => (factColumns.includes(fact) ? [] : [factOf(payslip.employee_id, fact)]))
                  .filter(Boolean)
                  .join(' · ');
                const noAccount = !wide && people.get(payslip.employee_id)?.payment_method === 'NO_BANK_ACCOUNT';
                const show = onShow(payslip.employee_id, name);
                /** A cell HR can add to: the calculated amount, what is not in it yet, and the button. */
                const entryCell = (kind: EntryKind, id: 'allowances' | 'overtime' | 'deductions', amount: number) => (
                  <td className={moneyClasses}>
                    <div className="flex flex-col items-end gap-1.5">
                      {amountOf(person, id, labelOf(id), amount)}
                      {kind === 'OVERTIME' ? <OvertimeRate payslip={payslip} /> : null}
                      {wide ? <EntryMarks changes={changes} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={add !== null} /> : null}
                      {wide && add ? <AddEntryButton kind={kind} name={name} onAdd={add} /> : null}
                    </div>
                  </td>
                );
                /** A total of the grouped table, with what is entered for it and not calculated yet. */
                const totalCell = (id: TotalColumn, kinds: readonly EntryKind[]) => {
                  const amount = totalAmount(id, payslip, sums);
                  return (
                    <td key={id} className={cn(moneyClasses, edge(id), 'bg-accent font-semibold')}>
                      <div className="flex flex-col items-end gap-1.5">
                        {amount === undefined ? '—' : amountOf(person, id, labelOf(id), amount)}
                        {kinds.map((kind) => (
                          <EntryMarks key={kind} changes={changes} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={add !== null} />
                        ))}
                        {/* The row stays the place to work (T-0197): what is added lands in this total. */}
                        {add ? kinds.map((kind) => <AddEntryButton key={kind} kind={kind} name={name} onAdd={add} />) : null}
                      </div>
                    </td>
                  );
                };
                /** Where what HR adds lands: the additions when the server groups them, else the gross. */
                const addsTo: TotalColumn = split ? 'additionTotal' : 'gross';
                const cells = (id: ColumnId) => {
                  if (isFactColumn(id)) return <td key={id} className={cn(tdClasses, edge(id))}>{(id === 'workDays' ? dayCount(payslip) : factOf(payslip.employee_id, id)) ?? '—'}</td>;
                  if (grouped && isItemColumn(id)) {
                    const amount = amounts.get(id);
                    return (
                      <td key={id} className={cn(moneyClasses, edge(id))}>
                        {amount === undefined ? '—' : amountOf(person, id, labelOf(id), amount)}
                        {id === 'EARNING:OVERTIME' ? <OvertimeRate payslip={payslip} /> : null}
                      </td>
                    );
                  }
                  if (id === 'deductionTotal') return totalCell(id, ['DEDUCTION']);
                  if (isTotalColumn(id)) return totalCell(id, id === addsTo ? ['ADDITION', 'OVERTIME'] : []);
                  if (isItemColumn(id)) return itemCell(id, labelOf(id));
                  if (isGroup(id)) {
                    return (
                      <Fragment key={id}>
                        {entryCell(id === 'allowances' ? 'ADDITION' : 'DEDUCTION', id, columns[id])}
                        {open[id].map((item) => itemCell(item.key, item.label))}
                      </Fragment>
                    );
                  }
                  if (id === 'overtime') return <Fragment key={id}>{entryCell('OVERTIME', id, columns.overtime)}</Fragment>;
                  if (id === 'diff') {
                    return (
                      <td key={id} className={cn(moneyClasses, edge(id))}>
                        <DiffCell diff={diff} amount={(halalas) => amountOf(person, id, labelOf(id), halalas, true)} joined={directory.byId.get(payslip.employee_id)?.hire_date?.slice(0, 7) === run.month} />
                      </td>
                    );
                  }
                  return <td key={id} className={cn(moneyClasses, edge(id), id === 'net' && 'font-semibold')}>{amountOf(person, id, labelOf(id), columns[id])}</td>;
                };
                return (
                  <tr key={payslip.employee_id} data-employee={payslip.employee_id} className={`border-t border-border ${highlighted ? 'bg-warning-bg' : ''}`}>
                    <th scope="row" className={cn(thClasses, 'align-top', pinned, scrolls && (highlighted ? 'bg-warning-bg' : 'bg-background'))}>
                      <div className="flex items-start justify-between gap-1">
                      <PickOne person={{ id: payslip.employee_id, name }} picking={picking}>
                        <PersonButton id={rowNameId(payslip.employee_id)} name={name} onOpen={() => setPanel({ id: payslip.employee_id, name })} />
                        <span className="block text-xs font-normal text-muted-foreground">
                          <bdi id={rowCodeId(payslip.employee_id)} dir="ltr" className="font-mono">{payslip.employee_code}</bdi>
                          {generalWarnings(payslip).length > 0 ? (
                            <span className="ms-2 inline-flex items-center gap-1 text-warning-fg">
                              <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
                              {t('table.hasWarnings', { count: generalWarnings(payslip).length })}
                            </span>
                          ) : null}
                        </span>
                        <MoneyWarnings payslip={payslip} />
                        {under ? <span className="block text-xs font-normal text-muted-foreground">{under}</span> : null}
                        {payslip.work_days && hasDayChanges(payslip.work_days) && !factColumns.includes('workDays') ? (
                          <span className="block text-xs font-normal text-muted-foreground">{daysOf(payslip)}</span>
                        ) : null}
                        {noAccount ? <span className="block text-xs font-normal text-warning-fg">{factOf(payslip.employee_id, 'payment')}</span> : null}
                        <PhoneNet halalas={columns.net} />
                        <CarriedForwardNote lines={carriedOf(payslip)} />
                      </PickOne>
                      {wide ? (
                        <RunRowMenu
                          runId={run.id}
                          employeeId={payslip.employee_id}
                          whoseIds={`${rowNameId(payslip.employee_id)} ${rowCodeId(payslip.employee_id)}`}
                          hasPayslip
                          onOpen={() => setPanel(person)}
                          onAdd={add}
                        />
                      ) : null}
                      </div>
                      {wide ? null : <PhoneEntries changes={changes} employeeId={payslip.employee_id} name={name} onShow={show} onAdd={add} />}
                    </th>
                    {visible.map(cells)}
                  </tr>
                );
              })}
            </tbody>
            <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                <th scope="row" className={cn(thClasses, pinned, scrolls && 'bg-background')}>
                  {partial ? t('table.totalShown', { n: rows.length }) : t('table.total')}
                  <PhoneNet halalas={sum((c) => c.net)} />
                </th>
                {visible.map(totalCells)}
              </tr>
            </tfoot>
          </table>
        </RunTableRegion>
      )}
      <SelectionBar
        chosen={chosen}
        hidden={hiddenOf(chosen, shown)}
        onClear={() => picking.onChosen(new Map())}
        onAdd={onAddMany}
        printing={print.busy}
        onPrint={printable.length > 0 ? () => print.print('chosen', printable, nameOf) : undefined}
      >
        {without.length > 0 ? (
          <p className="mt-2 text-warning-fg">{t('print.without', { count: without.length, names: without.join(t('common.comma')) })}</p>
        ) : null}
        <PrintResult print={print} scope="chosen" run={run} outdated={changed} nameOf={nameOf} />
      </SelectionBar>
      {parts && !parts.person ? (
        <TotalPanel run={run} payslips={rows.map(({ payslip }) => payslip)} column={parts.column} columnLabel={parts.label} lineLabel={lineLabel} groups={itemGroups} onClose={() => setParts(null)} />
      ) : null}
      {parts?.person && partsOf ? (
        <AmountPanel
          run={run}
          payslip={partsOf}
          name={parts.person.name}
          column={parts.column}
          columnLabel={parts.label}
          entries={entered.filter((entry) => entry.employee_id === partsOf.employee_id && !month.isNew(entry))}
          pending={changed}
          lineLabel={lineLabel}
          diff={diffs.get(partsOf.employee_id)}
          comparison={comparison.state.status === 'ready' ? comparison.state.data : null}
          groups={itemGroups}
          onWhole={() => setPanel(parts.person)}
          onClose={() => setParts(null)}
        />
      ) : null}
      {panel ? (
        <EmployeePayPanel
          {...panelMonth(month)}
          employeeId={panel.id}
          name={panel.name}
          code={inPanel?.employee_code ?? ''}
          about={(['jobTitle', 'department', 'payment'] as const).flatMap((fact) => factOf(panel.id, fact) ?? []).join(' · ')}
          payslip={inPanel}
          changes={changes}
          lineLabel={lineLabel}
          onAdd={onAdd?.(panel.id, panel.name) ?? null}
          onClose={() => setPanel(null)}
        />
      ) : null}
    </>
  );
}

/** The run's table is on the page once: the employee id makes the ids of his name and number unique. */
const rowNameId = (employeeId: string) => `run-row-name-${employeeId}`;
const rowCodeId = (employeeId: string) => `run-row-code-${employeeId}`;

/**
 * The table's frame. `bounded` (the grouped table): never taller than the screen and scrolling in both directions inside,
 * so that its head can stay on top while the rows move: a frame that scrolls only sideways would carry the head away
 * with the page. The scroll padding keeps a row reached by the keyboard out from under the head.
 */
function RunTableRegion({ label, bounded, children }: { label: string; bounded: boolean; children: ReactNode }) {
  return (
    <div
      className={cn(
        'rounded-card border border-border outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
        // On paper every row is printed, not one screen of them.
        bounded ? 'max-h-dvh scroll-pt-28 overflow-auto print:max-h-none print:overflow-visible' : 'overflow-x-auto',
      )}
      role="region"
      aria-label={label}
      tabIndex={0}
      data-bounded={bounded ? '' : undefined}
    >
      {children}
    </div>
  );
}

/** "2:00 hours × 79.34" under the overtime: what one hour was worth, from the payslip itself. */
function OvertimeRate({ payslip }: { payslip: Payslip }) {
  const { t } = usePayrollTranslation();
  const line = payslip.lines.find((one) => one.kind === 'EARNING' && one.code === 'OVERTIME');
  if (!line?.quantity || line.unit !== 'MINUTES') return null;
  const fromSheet = payslip.facts.attendance?.overtime_minutes ?? 0;
  return (
    <span className="flex flex-col items-end text-xs text-muted-foreground">
      <span>{t('payslip.hours', { h: formatHours(line.quantity) })}</span>{' '}
      {fromSheet > 0 ? <span>{t('runAttendance.accepted', { h: formatHours(fromSheet) })}</span> : null}{' '}
      <span>
        × <Sar halalas={Math.round((line.amount * 60) / line.quantity)} />
      </span>
    </span>
  );
}

/** Net difference vs last month: the signed amount + a word (never colour alone). */
function DiffCell({ diff, amount, joined }: { diff: ComparisonItem | undefined; amount: (halalas: number) => ReactNode; /** Hired in this month: only then is he "new". */ joined: boolean }) {
  const { t } = usePayrollTranslation();
  if (!diff) return <span className="text-muted-foreground">—</span>;
  if (diff.change === 'NEW') {
    return (
      <Badge tone="info" icon={PlusIcon}>
        {t(joined ? 'diff.NEW' : 'diff.NOT_PREVIOUS')}
      </Badge>
    );
  }
  if (diff.net_difference === 0) return <span className="text-muted-foreground">{t('diff.same')}</span>;
  return (
    <span className="font-semibold">
      {amount(diff.net_difference)}{' '}
      <span className="sr-only">{diff.net_difference > 0 ? t('diff.up') : t('diff.down')}</span>
    </span>
  );
}

// --- one-off entries ------------------------------------------------------------------------------

/** Every entry of the month in one list. */
function EntriesPanel({ month }: { month: RunMonth }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const { run, entries, items, editable, isNew } = month;
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [editing, setEditing] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  const sectionRef = useRef<HTMLElement>(null);
  const lineLabel = useLineLabel();

  if (entries.state.status === 'loading') return <LoadingState lines={4} />;
  if (entries.state.status === 'failed') return <ApiFailureState failure={entries.state.failure} onRetry={entries.reload} />;
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const caption = t('entries.caption');

  return (
    <section ref={sectionRef} tabIndex={-1} aria-label={t('run.tab.entries')} className="outline-none">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        {editable ? <p className="text-sm text-muted-foreground">{t('entries.hint')}</p> : null}
        {editable ? (
          <Button type="button" onClick={() => setAdding(true)}>
            <PlusIcon aria-hidden="true" />
            {t('entries.add')}
          </Button>
        ) : null}
      </div>
      {items.length === 0 ? (
        <EmptyState icon={CalculatorIcon} title={t('entries.emptyTitle')} description={t('entries.empty')} />
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('entries.kindLabel')}</th>
                <th scope="col" className={thClasses}>{t('entries.typeLabel')}</th>
                <th scope="col" className={moneyClasses}>{t('col.value')}</th>
                <th scope="col" className={thClasses}>{t('col.note')}</th>
                <th scope="col" className={thClasses}>{t('col.files')}</th>
                {editable ? <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th> : null}
              </tr>
            </thead>
            <tbody>
              {items.map((entry) => (
                <tr key={entry.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{nameOf(entry.employee_id)}</th>
                  <td className={tdClasses}>{t(`kind.${entry.kind}`)}</td>
                  <td className={tdClasses}>
                    {lineLabel(entry)}
                    {isNew(entry) ? null : <CorrectedNote entry={entry} stale={run.needs_recalculation} />}
                    <LegalHint entry={entry} />
                  </td>
                  <td className={moneyClasses}>
                    {entry.kind === 'DEDUCTION' && entry.amount !== null ? <Sar halalas={-entry.amount} unit /> : <EntryValue entry={entry} />}
                  </td>
                  <td className={tdClasses}>{entry.note ?? '—'}</td>
                  <td className={tdClasses}>
                    {editable || hasFiles(entry) ? (
                      <EntryFilesButton
                        entry={entry}
                        editable={editable}
                        of={`${lineLabel(entry)} ${nameOf(entry.employee_id)}`}
                        onOpen={() => setFilesOf(entry)}
                      />
                    ) : (
                      '—'
                    )}
                  </td>
                  {editable ? (
                    <td className={tdClasses}>
                      <EditEntryButton
                        entry={entry}
                        of={`${lineLabel(entry)} ${nameOf(entry.employee_id)}`}
                        variant="ghost"
                        onEdit={() => setEditing(entry)}
                      />
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => setRemoving(entry)}
                      >
                        <Trash2Icon aria-hidden="true" />
                        {t('entries.remove')}{' '}
                        <span className="sr-only">{nameOf(entry.employee_id)}</span>
                      </Button>
                    </td>
                  ) : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      {adding ? (
        <EntryDialog
          run={run}
          employees={directory.list}
          existing={items}
          title={() => t('entries.addTitle')}
          description={t('entries.addHint')}
          onClose={(unsure) => {
            setAdding(false);
            if (unsure) {
              entries.reload();
              month.onStale();
            }
          }}
          onRefused={(refusal) => (refusal === 'closed' ? month.onStale() : undefined)}
          onSaved={(entry, now) => {
            setAdding(false);
            month.onSaved(entry, now);
          }}
        />
      ) : null}
      {editing ? (
        <EditEntryDialog
          run={run}
          entry={items.find((item) => item.id === editing.id) ?? editing}
          entries={items}
          onClose={() => setEditing(null)}
          onRefused={month.onStale}
          onStale={month.onEntryStale}
          onEdited={(before, after) => {
            setEditing(null);
            month.onEdited(before, after);
          }}
        />
      ) : null}
      {filesOf ? (
        <EntryFilesDialog
          entry={filesOf}
          readOnly={!editable}
          onClose={() => {
            setFilesOf(null);
            // Quietly: the table stays, so the focus returns to the button that was pressed.
            month.onFilesClosed();
          }}
        />
      ) : null}
      {removing ? (
        <DeleteEntryDialog
          entry={removing}
          month={run.month}
          onClose={() => setRemoving(null)}
          onRefused={month.onStale}
          onDeleted={() => {
            setRemoving(null);
            month.onDeleted(removing);
            // The row's button is gone: focus stays in this section.
            requestAnimationFrame(() => sectionRef.current?.focus());
          }}
        />
      ) : null}
    </section>
  );
}
