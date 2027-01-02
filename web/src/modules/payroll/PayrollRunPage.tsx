import { ArrowRightIcon, CalculatorIcon, CalendarDaysIcon, HistoryIcon, InfoIcon, LandmarkIcon, ListChecksIcon, ListIcon, PlusIcon, Trash2Icon, UploadIcon, UsersIcon } from 'lucide-react';
import { AddedPeople } from './landing/AddedPeople';
import { RunActivity } from './landing/RunActivity';
import { type RefObject, Suspense, lazy, useEffect, useRef, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { CellEntriesDialog } from './CellEntriesDialog';
import { DeleteEntryDialog, EntryDialog, type EntryPays } from './EntryDialog';
import { EntryFileDialog, type EntryFileEnd } from './EntryFileDialog';
import { EntryFilesButton, EntryFilesDialog, hasFiles } from './EntryFiles';
import { EditEntryButton, EditEntryDialog } from './EntryList';
import { entryRefusalOf, isOpenRun } from './entryMonth';
import { RunExclusions } from './holds/RunExclusions';
import { type LateChanges, lateDifferences, lateNow } from './lateChanges';
import { LateChangesPanel } from './LateChangesPanel';
import { LateJoiners, LateJoinersLine, useLateJoiners } from './lateJoiners/LateJoiners';
import { LegalHint, LegalHintsProvider, TripTwiceHint } from './LegalHints';
import { usePayGroups, useRunOwner } from './payGroups/PayGroupUi';
import { otherGroups } from './payGroups/payGroupsModel';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { EntryKind, PayrollRun, RunEntry } from './payrollTypes';
import { CorrectedNote, EntryValue, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities, useLineLabel } from './payrollUi';
import { ReturnNotice, runReturnOf, useRunRequest } from './ReturnedRun';
import type { DrawerPerson } from './run/AmountDrawer';
import { EmployeesTable } from './run/EmployeesTable';
import { DraftTable } from './run/DraftTable';
import { LastEntryFile } from './run/LastEntryFile';
import { payNotesOf } from './run/payNotes';
import { readPayslips } from './run/payslips';
import type { Picking } from './run/picking';
import { paidFiguresOf } from './run/paidFigures';
import { type PageItem, RunActions } from './run/RunActions';
import { type RunData, useKept, useRunData } from './run/runData';
import { RunChanged } from './run/RunChanged';
import { RunDrawer } from './run/RunDrawer';
import { RunFigures } from './run/RunFigures';
import { DesignSwitch, LeftOutButton, RunHeader } from './run/RunHeader';
import { LineButton, RunLine } from './run/RunLine';
import type { AddEntry, AddFor, RunMonth, ShowFor } from './run/runMonth';
import { useRunFiles } from './run/runFiles';
import { RunNotes, SendNotes } from './run/RunNotes';
import { RunStages, SkippedStages } from './run/RunStages';
import { RunToast, type Said } from './run/RunToast';
import { SideDrawer } from './run/SideDrawer';
import { forgetShown } from './run/tableAddress';
import { RunAttendanceDetails, SheetOvertime } from './RunAttendanceBlock';
import { unconfirmedMoved, useRunAttendance } from './runAttendance';
import { isOutside } from './EntryWayField';
import { byUsualHour } from './OvertimeExplanation';
import { OutsideMark } from './OutsideRun';
import { type ChangedEntry, uncalculatedChanges, withDeleted, withEdited } from './runEntries';
import type { Chosen } from './RunSelection';
import { useRunSummary } from './RunSummary';
import { UncalculatedBar } from './RunTableEntries';
import { useTableView } from './RunTableView';
import { showsIdentity } from './tableView';
import { HalfMoves, HalfMovesLine, useHalfMoves } from './sending/HalfMoves';
import { SendingStops, SendingStopsLine, useSendingStops } from './sending/SendingStops';
import { isTrial } from './trial/trialModel';
import { UnpaidRaises, UnpaidRaisesLine, useUnpaidRaises } from './unpaidRaises/UnpaidRaises';
import { UnreadMessages } from './unread';
import { mayBeOutdated } from './payrollModel';
import { usePayrollTranslation } from './usePayrollTranslation';
import { useRecordRights, useRunRights, WhileInView } from './groupRights';
import { RunPeopleContext, useRunDirectory } from './run/runDirectory';

/** Only for a reopened run, and only with its right (T-0244 S2): its own chunk. */
const ReopenHistory = lazy(() => import('./reopen/ReopenHistory').then((module) => ({ default: module.ReopenHistory })));
/** Only once somebody stops a salary or pays it again (T-0278 S3): its own chunk. */
const SalaryStop = lazy(() => import('./run/SalaryStop').then((module) => ({ default: module.SalaryStop })));
/** Only once somebody edits a salary (T-0278 S6): its own chunk. */
const EditSalary = lazy(() => import('./run/salary/EditSalary').then((module) => ({ default: module.EditSalary })));
/** Only once somebody is moved to another group (T-0280 S5): its own chunk. */
const MovePerson = lazy(() => import('./payGroups/MovePerson').then((module) => ({ default: module.MovePerson })));
/** Only for a skipped run (T-0244 S5): its own chunk. */
const SkippedRun = lazy(() => import('./skip/SkippedRun').then((module) => ({ default: module.SkippedRun })));
/** Only for a calculated run and a holder of payroll.run.export (T-0244 S9): its own chunk. */
const SummaryPdfButton = lazy(() => import('./trial/SummaryPdfButton').then((module) => ({ default: module.SummaryPdfButton })));
/** The report of the run (T-0278 S4): its own chunk, loaded when somebody opens it. */
const RunReport = lazy(() => import('./run/RunReport').then((module) => ({ default: module.RunReport })));
/** The bank file (WPS, T-0244 S9a): its own chunk, loaded when somebody asks. */
const BankFileDialog = lazy(() => import('./bankFile/BankFileDialog').then((module) => ({ default: module.BankFileDialog })));
/** The Mudad pre-check (T-0244 S9a): its own chunk. */
const MudadCheckPanel = lazy(() => import('./bankFile/MudadCheck').then((module) => ({ default: module.MudadCheckPanel })));

/** The table per employee, or every entry of the month in one list. */
type Tab = 'employees' | 'entries';
type Panel = { kind: 'leftOut' | 'notes' | 'stops' | 'halves' | 'late' | 'returned' | 'mudad' | 'lateJoiners' | 'unpaidRaises' | 'activity' | 'added' } | { kind: 'attendance'; returnTo?: RefObject<HTMLElement | null> };

const NOBODY: ReadonlySet<string> = new Set();

/** `/payroll/runs/<id>` — one run: its stage, its figures, its next step, the table per employee, one-off entries. */
export function PayrollRunPage({ runId }: { runId: string }) {
  return (
    <UnreadMessages key={runId}>
      <RunLoader runId={runId} />
    </UnreadMessages>
  );
}

function RunLoader({ runId }: { runId: string }) {
  const client = useApiClient();
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  return (
    <WhileInView payGroupId={run.state.data.pay_group_id}>
      <RunView run={run.state.data} onRun={run.setData} onReload={run.reload} />
    </WhileInView>
  );
}

function RunView({ run, onRun, onReload }: { run: PayrollRun; onRun: (next: PayrollRun) => void; onReload: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const entities = useLegalEntities();
  const ownerOf = useRunOwner(entities);
  // T-0250 S1: the run names its pay group once its legal entity has one besides the default group.
  const payGroups = usePayGroups(run.legal_entity_id);
  const permissions = usePermissions();
  const [tab, setTab] = useState<Tab>('employees');
  /** Only the people with warnings; `turn` counts how often the run notes asked for them, each time in a fresh table. */
  const [warned, setWarned] = useState({ on: false, turn: 0 });
  const [said, setSaid] = useState<Said | null>(null);
  const entries = useApiLoad(() => payrollApi.listEntries(client, run.id), [client, run.id]);
  const entriesTurn = useRef(0);
  const [changedEntries, setChangedEntries] = useState<ChangedEntry[]>([]);
  const [chosen, setChosen] = useState<Chosen>(new Map());
  /** Somebody is choosing people: the table has its boxes. */
  const [selecting, setSelecting] = useState(false);
  const [salary, setSalary] = useState<{ person: { id: string; name: string }; held: boolean } | null>(null);
  /** Somebody left out who is to be paid by another group. */
  const [moving, setMoving] = useState<{ id: string; code: string; name: string } | null>(null);
  /** A move that was not done, or is not known: it stands over the list until the next one or until the list closes. */
  const [unmoved, setUnmoved] = useState<string | null>(null);
  const unmovedRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (unmoved) unmovedRef.current?.focus();
  }, [unmoved]);
  const [editingSalary, setEditingSalary] = useState<DrawerPerson | null>(null);
  /** Whose salary was changed here, and after which calculation: the server says only that the run is out of date. */
  const [newSalaries, setNewSalaries] = useState<{ after: string | null; ids: ReadonlySet<string> }>({ after: null, ids: new Set() });
  const [uploading, setUploading] = useState(false);
  const [makingBankFile, setMakingBankFile] = useState(false);
  const report = useReportInUrl(run.id);
  const [noReport, setNoReport] = useState<'notYet' | 'denied' | null>(null);
  const [calculating, setCalculating] = useState(false);
  const [calculateFailure, setCalculateFailure] = useState<ApiFailure | null>(null);
  const [lateChanges, setLate] = useState<LateChanges | null>(null);
  const late = lateNow(lateChanges, run);
  const refused = late?.step === 'refused' ? late : null;
  const request = useRunRequest(run);
  const returned = runReturnOf(run, request);
  const attendance = useRunAttendance(run);
  const stops = useSendingStops(run);
  const lateJoiners = useLateJoiners(run);
  const unpaidRaises = useUnpaidRaises(run);
  // One answer for the figures and the table (T-0278 S2): they always belong to the same calculation.
  const tableView = useTableView();
  const readsPeople = useRecordRights().can(PERMISSION.employeeRead);
  const wide = useIsWide();
  const data = useRunData(run, wide && readsPeople && showsIdentity(tableView.view), readsPeople);
  const columnLabel = useLineLabel(data.columns.status === 'ready' ? (data.columns.data?.columns ?? []) : []);
  const { exclusions } = data;
  const people = data.payslips.status === 'ready' ? data.payslips.data.people : undefined;
  const notes = payNotesOf(data.payslips);
  const summary = useRunSummary(run);
  const summaryState = useKept(summary.state);
  const { design } = tableView.view;
  const [panel, setPanel] = useState<Panel | null>(null);
  // An open panel says itself what was done in it; a message over it would also take its Escape key.
  const saidNow = (text: string) => setSaid((prev) => ({ id: (prev?.id ?? 0) + 1, text }));
  const say = (text: string) => (panel ? undefined : saidNow(text));
  const sectionsRef = useRef<HTMLDivElement>(null);

  const may = useRunRights(run);
  /** Calculates and sends the run. */
  const mayPrepare = may('PREPARE');
  /** Holds a salary and records a consent: for the whole company only. */
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  // The entries are money: their own right (T-0244 S3); calculating and sending stay with mayPrepare.
  const holdsAmountsRight = may('EDIT_AMOUNTS');
  // A trial run takes no entry at all (T-0244 S9, server 409 TRIAL_RUN): they would be deleted with it.
  const mayEditAmounts = holdsAmountsRight && !isTrial(run);
  const open = isOpenRun(run);
  const items = entries.state.status === 'ready' ? entries.state.data.items : [];
  const halves = useHalfMoves(run, items, open && mayEditAmounts && entries.state.status === 'ready');
  const changes = uncalculatedChanges(items, changedEntries, run.calculated_at);
  const entriesChanged = changes.added + changes.edited + changes.removed > 0;
  const changed = run.needs_recalculation || entriesChanged;
  /** Something decided after the calculation may have moved the pay: it can be sent, and the server finds out (T-0290). */
  const possibly = open && !entriesChanged && mayBeOutdated(run);
  // A run that was never calculated has its own button above until something is entered.
  const bar = open && !refused && (run.status === 'DRAFT' ? mayPrepare && changes.added > 0 : changed && !possibly);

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
    if (message) say(message);
    // A raise saved from here is in the list before the run is calculated again.
    unpaidRaises.reload();
    const fresh = await callApi(() => payrollApi.getRun(client, run.id));
    if (fresh.ok) onRun(fresh.data);
    // After a change the old recalculation flag must not stay on screen; after a refusal the open form must.
    else if (message) onReload();
  }

  /** `accepted` = the mark of the people who are paid without attendance. 'changed' = they are others by now: asked again, no failure. */
  async function calculate(accepted?: string): Promise<'done' | 'changed' | 'failed'> {
    setCalculating(true);
    setCalculateFailure(null);
    // After a refusal HR sees who changed and by how much: the payslips before and after.
    const before = refused ? await readPayslips(client, run.id) : null;
    const outcome = await callApi(() => payrollApi.calculate(client, run.id, accepted));
    const after = before?.ok && outcome.ok ? await readPayslips(client, run.id) : null;
    // The answer was lost: it may have been calculated all the same (q1131-1).
    if (!outcome.ok && isUnsure(outcome.failure)) await reread(null);
    setCalculating(false);
    if (!outcome.ok) {
      if (unconfirmedMoved(outcome.failure)) return 'changed';
      setCalculateFailure(outcome.failure);
      if (entryRefusalOf(outcome.failure.details) === 'closed') void reread(null);
      return 'failed';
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
    say(t('run.done.calculated'));
    void refreshEntries();
    return 'done';
  }

  function saved(entry: RunEntry, now: PayrollRun) {
    showEntries([...items, entry]);
    void reread(t(isOutside(entry) ? 'saved.outside' : now.status === 'DRAFT' ? 'saved.draft' : 'saved.calculated'));
  }

  function savedMany(added: RunEntry[]) {
    showEntries([...items, ...added]);
    // Done for this group: the bar with the recalculation takes its place.
    endSelecting();
    const text = t('saved.many', { count: added.length });
    void reread(added.some(isOutside) ? `${text} ${t('saved.manyOutside')}` : text);
  }

  /** From the run notes to the people behind them: nothing else that was searched or filtered hides one of them. */
  function showWarned() {
    // Neither a search nor a filter of before may hide them.
    forgetShown(tableView.who);
    setWarned(({ turn }) => ({ on: true, turn: turn + 1 }));
    showTab('employees');
  }

  /** To the head of the table or of the entries, for the keyboard and a screen reader too. */
  function goToSections() {
    requestAnimationFrame(() => {
      sectionsRef.current?.focus();
      sectionsRef.current?.scrollIntoView?.({ block: 'start' });
    });
  }

  function showTab(next: Tab) {
    setPanel(null);
    setTab(next);
    goToSections();
  }

  /** The boxes go, and nobody stays chosen out of sight. */
  function endSelecting() {
    setChosen(new Map());
    setSelecting(false);
    goToSections();
  }

  function fileClosed({ saved: count, reread: doubt }: EntryFileEnd) {
    setUploading(false);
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
    void reread(t(isOutside(after) && !isOutside(before) ? 'saved.nowOutside' : 'saved.edited'));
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
    onSalary: open && mayManage && !isTrial(run) ? (person, held) => setSalary({ person, held }) : null,
    onEditSalary: open && !isTrial(run) && permissions.can(PERMISSION.employeeWrite) && permissions.can(PERMISSION.payrollRunRead) ? setEditingSalary : null,
    newSalaries: run.needs_recalculation && newSalaries.after === run.calculated_at ? newSalaries.ids : NOBODY,
    loansOpen: open && !isTrial(run),
    onLoanChanged: (message) => void reread(message),
  };

  const entityName = ownerOf(run);
  const outdated = open && changed;
  const files = useRunFiles(run);
  const mayRead = may('VIEW');
  // Its reader has the right to the run, or is asked to approve it, which only the answer tells (q955-5).
  const hasSummary = !!run.calculated_at && summary.problem !== 'hidden' && (mayRead || (summaryState.status === 'ready' && summaryState.data !== null));
  // The link of a report that is not there: said once, and the address no longer asks for it (q974-9).
  const missingReport = !report.isOpen ? null : !run.calculated_at ? 'notYet' : summary.problem === 'hidden' || (!mayRead && summaryState.status === 'ready' && !summaryState.data) ? 'denied' : null;
  useEffect(() => {
    if (!missingReport) return;
    setNoReport(missingReport);
    report.drop();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once for each time it is asked for
  }, [missingReport]);
  const editable = open && mayEditAmounts;
  const ownGroup = payGroups.groups.find(({ id }) => id === run.pay_group_id);
  // A trial run has nobody of its own; moving somebody is for the whole company only.
  const mayMove = mayManage && !isTrial(run) && ownGroup !== undefined && otherGroups(payGroups.groups, ownGroup).length > 0;
  const leftOutCount = exclusions.total;
  const readAgain = () => {
    void refreshEntries();
    void reread(null);
  };

  const summaryPdf =
    files.summary ? (
      <Suspense fallback={null}>
        <SummaryPdfButton run={run} label={hasSummary ? t('tools.report.download') : undefined} />
      </Suspense>
    ) : null;
  const pageItems: PageItem[] = [
    { key: 'entries', icon: ListIcon, label: t('run.tab.entries'), onSelect: () => showTab('entries') },
    ...((run.calculated_at || editable) && !selecting
      ? [
          {
            key: 'pick',
            icon: ListChecksIcon,
            label: t('runPage.pick.start'),
            onSelect: () => {
              setSelecting(true);
              showTab('employees');
            },
          },
        ]
      : []),
    { key: 'attendance', icon: CalendarDaysIcon, label: t('runPage.sheet.details'), onSelect: () => setPanel({ kind: 'attendance' }) },
    ...(run.calculated_at && mayRead ? [{ key: 'mudad', icon: LandmarkIcon, label: t('mudad.title'), onSelect: () => setPanel({ kind: 'mudad' }) }] : []),
    { key: 'notes', icon: InfoIcon, label: t('runPage.notes.title'), onSelect: () => setPanel({ kind: 'notes' }) },
    // Once it is locked or skipped nobody comes to it any more.
    ...(run.status !== 'LOCKED' && run.status !== 'SKIPPED' ? [{ key: 'added', icon: UsersIcon, label: t('addedPeople.open'), onSelect: () => setPanel({ kind: 'added' }) }] : []),
    { key: 'activity', icon: HistoryIcon, label: t('runLog.title'), onSelect: () => setPanel({ kind: 'activity' }) },
  ];
  // Kept between the pages of a skipped and a restored month.
  const toast = (
    <>
      <RunChanged
        run={run}
        onReload={(fresh) => {
          onRun(fresh);
          void refreshEntries();
        }}
      />
      <RunToast said={said} />
    </>
  );

  if (run.status === 'SKIPPED') {
    // A skipped month has no totals, tabs or stages (u831-6): what it is, the notice, and earlier reopenings.
    return (
      <>
        <RunHeader run={run} entityName={entityName} />
        <SkippedStages run={run} groups={payGroups.groups} />
        <Suspense fallback={null}>
          <SkippedRun
            run={run}
            onUnskipped={(next) => {
              onRun(next);
              say(t('skip.undo.done'));
            }}
            onStale={() => void reread(null)}
          />
        </Suspense>
        {(run.reopen_count ?? 0) > 0 ? (
          <Suspense fallback={null}>
            <ReopenHistory run={run} />
          </Suspense>
        ) : null}
        {toast}
      </>
    );
  }

  return (
    <RunPeopleContext value={people}>
    <LegalHintsProvider warnings={entries.state.status === 'ready' ? entries.state.data.legal_warnings : undefined}>
      <RunActions
        header={({ main, menu }) => (
          <>
            <RunHeader
              run={run}
              entityName={entityName}
              actions={
                <>
                  {run.calculated_at ? <DesignSwitch design={design} onDesign={(next) => tableView.change({ ...tableView.view, design: next })} /> : null}
                  {design === 'new' && hasSummary ? (
                    <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={report.open}>
                      {t('runPage.report')}
                    </Button>
                  ) : null}
                  {main}
                  {leftOutCount !== null || exclusions.failed ? <LeftOutButton count={leftOutCount} onOpen={() => setPanel({ kind: 'leftOut' })} /> : null}
                  {menu}
                </>
              }
            />
            <RunStages run={run} attendance={attendance} notes={notes} returned={returned} request={request} groups={payGroups.groups} onDetails={(returnTo) => setPanel({ kind: 'attendance', returnTo })} />
          </>
        )}
        pageItems={pageItems}
        lines={
          <>
            {noReport === 'denied' || (noReport === 'notYet' && !run.calculated_at) ? <RunLine tone="info">{t(`tools.report.${noReport}`)}</RunLine> : null}
            <HalfMovesLine halves={halves} onOpen={() => setPanel({ kind: 'halves' })} />
            <UnpaidRaisesLine raises={unpaidRaises} onOpen={() => setPanel({ kind: 'unpaidRaises' })} />
            <LateJoinersLine late={lateJoiners} onOpen={() => setPanel({ kind: 'lateJoiners' })} />
            <SendingStopsLine stops={stops} run={run} onOpen={() => setPanel({ kind: 'stops' })} />
          </>
        }
        sendNotes={<SendNotes run={run} notes={payNotesOf(data.payslipsNow)} attendance={attendance} stops={stops} entries={items} />}
        payslips={data.payslipsNow}
        paid={paidFiguresOf(run, summary, exclusions)}
        onPaidAgain={() => {
          summary.reload();
          exclusions.reload();
        }}
        onPayslipsAgain={data.reloadPayslips}
        stops={stops}
        run={run}
        entityName={entityName}
        returned={returned}
        request={request}
        late={late}
        onLateDetails={() => setPanel({ kind: 'late' })}
        onReturnDetails={() => setPanel({ kind: 'returned' })}
        onRefused={(at, people, calculatedAt, sheet) => setLate({ step: 'refused', at, people, count: (refused?.count ?? 0) + 1, sheet, calculatedAt })}
        attendance={attendance}
        onReviewEntries={() => showTab('entries')}
        calculating={calculating}
        calculateHere={!refused}
        outdated={outdated && !possibly}
        possibly={possibly}
        calculateFailure={bar ? null : calculateFailure}
        onCalculate={calculate}
        onChanged={(next, message) => {
          onRun(next);
          if (message) say(message);
        }}
        onBankFile={() => setMakingBankFile(true)}
      />
      <RunFigures
        run={run}
        columns={data.columns}
        summary={summaryState.status === 'ready' ? summaryState.data : null}
        summaryLoading={summaryState.status === 'loading'}
        people={people}
        comparisonFailed={summary.problem === 'failed'}
        onCompareAgain={summary.reload}
        design={design}
        outdated={outdated}
        refreshing={data.refreshing}
        leftOut={data.leftOutTotal ?? 0}
        onSummary={hasSummary ? report.open : null}
        onNewer={() => void reread(null)}
      />
      <div ref={sectionsRef} tabIndex={-1} className="mb-4 flex scroll-mt-24 flex-wrap items-center justify-between gap-x-4 gap-y-2 outline-none">
        <h2 className="text-lg font-semibold">{tab === 'entries' ? t('run.tab.entries') : t(design === 'old' ? 'runPage.table.titleOld' : 'runPage.table.title')}</h2>
        {tab === 'entries' ? (
          <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => showTab('employees')}>
            <ArrowRightIcon className="ltr:rotate-180" aria-hidden="true" />
            {t('runPage.table.back')}
          </Button>
        ) : null}
      </div>
      {tab === 'employees' ? (
        <EmployeesSection
          month={month}
          data={data}
          tableView={tableView}
          changedEntries={changedEntries}
          warned={warned}
          onWarnedOnly={(on) => setWarned((prev) => ({ ...prev, on }))}
          chosen={chosen}
          onChosen={setChosen}
          onEndSelecting={selecting ? endSelecting : null}
          onUpload={() => setUploading(true)}
          onSaid={say}
          onReport={hasSummary ? report.open : null}
          onBankFile={() => setMakingBankFile(true)}
        />
      ) : (
        <>
          {attendance.state.status === 'ready' && attendance.state.data.overtime.length > 0 ? (
            <div className="mb-4">
              <SheetOvertime attendance={attendance.state.data} open />
            </div>
          ) : null}
          <EntriesPanel month={month} onUpload={() => setUploading(true)} />
        </>
      )}
      {bar ? (
        <UncalculatedBar
          run={run}
          changes={changes}
          mayManage={mayPrepare}
          calculating={calculating}
          failure={calculateFailure}
          // One bar at a time at the bottom of the window.
          pinned={tab !== 'employees' || !selecting}
          onCalculate={() => void calculate()}
        />
      ) : null}
      {report.isOpen && hasSummary ? (
        <Suspense fallback={null}>
          <RunReport run={run} entityName={entityName} company={entities.list.find(({ id }) => id === run.legal_entity_id)} summary={summary} outdated={outdated} download={summaryPdf} onClose={report.close} />
        </Suspense>
      ) : null}
      {panel?.kind === 'leftOut' ? (
        <SideDrawer title={t('runPage.leftOut')} description={leftOutCount === 0 ? undefined : t('exclusions.lead')} onClose={() => { setPanel(null); setUnmoved(null); }}>
          <div ref={unmovedRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
            {unmoved ? <InlineMessage tone="warning" className="whitespace-pre-line">{unmoved}</InlineMessage> : null}
          </div>
          <RunExclusions run={run} exclusions={exclusions} outdated={outdated} onPayAgain={month.onSalary && ((person) => month.onSalary?.(person, true))} onMove={mayMove ? (person) => { setUnmoved(null); setMoving(person); } : null} />
        </SideDrawer>
      ) : null}
      {moving ? (
        <Suspense fallback={null}>
          <MovePerson
            run={run}
            person={moving}
            groups={payGroups.groups}
            onClose={() => setMoving(null)}
            onMoved={(message, complete) => {
              setMoving(null);
              // The drawer under it says nothing of a later month.
              if (complete) saidNow(message);
              else setUnmoved(message);
            }}
          />
        </Suspense>
      ) : null}
      {panel?.kind === 'attendance' ? (
        <RunDrawer title={t('runAttendance.title')} returnTo={panel.returnTo} onClose={() => setPanel(null)}>
          <RunAttendanceDetails run={run} attendance={attendance} editable={open && mayManage && permissions.can(PERMISSION.payrollRunEditAmounts)} onRun={onRun} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'activity' ? <RunActivity run={run} onClose={() => setPanel(null)} /> : null}
      {panel?.kind === 'added' ? <AddedPeople run={run} onClose={() => setPanel(null)} /> : null}
      {panel?.kind === 'notes' ? (
        <RunDrawer title={t('runPage.notes.title')} onClose={() => setPanel(null)}>
          <RunNotes run={run} request={request} returned={returned} notes={notes} stops={stops} entries={items} mayManage={mayPrepare} mayEdit={mayEditAmounts} onEntries={() => showTab('entries')} onWarned={showWarned}>
            {/* The summary has the same button; somebody who may only export has no summary. */}
            {hasSummary || !summaryPdf ? null : <div className="flex flex-wrap gap-2">{summaryPdf}</div>}
          </RunNotes>
        </RunDrawer>
      ) : null}
      {panel?.kind === 'stops' ? (
        <RunDrawer title={t(stops.refused?.at === 'lock' ? 'lock.refusedTitle' : stops.refused ? 'send.refusedTitle' : 'runPage.line.whoStops')} onClose={() => setPanel(null)}>
          <SendingStops halves={halves} stops={stops} run={run} entries={items} editable={editable} onEdited={edited} onDeleted={removed} onStale={readAgain} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'halves' ? (
        <RunDrawer title={t('runPage.line.unfinished')} onClose={() => setPanel(null)}>
          <HalfMoves halves={halves} run={run} onEdited={edited} onDeleted={removed} onStale={readAgain} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'unpaidRaises' ? (
        <RunDrawer title={t('unpaidRaises.title')} onClose={() => setPanel(null)}>
          <UnpaidRaises raises={unpaidRaises} labelOf={columnLabel} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'lateJoiners' ? (
        <RunDrawer title={t('lateJoiners.title')} onClose={() => setPanel(null)}>
          <LateJoiners run={run} late={lateJoiners} editable={editable} onChanged={readAgain} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'late' && late ? (
        <RunDrawer title={t(late.step === 'compared' ? 'late.comparedTitle' : late.at === 'lock' ? 'lock.refusedTitle' : 'send.refusedTitle')} onClose={() => setPanel(null)}>
          <LateChangesPanel late={late} run={run} mayManage={mayPrepare} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'returned' ? (
        <RunDrawer title={t('runPage.line.returned')} onClose={() => setPanel(null)}>
          <ReturnNotice run={run} returned={returned} mayManage={mayPrepare} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'mudad' ? (
        <RunDrawer title={t('mudad.title')} onClose={() => setPanel(null)}>
          <Suspense fallback={null}>
            <MudadCheckPanel key={`mudad-${run.calculated_at}`} run={run} outdated={outdated} />
          </Suspense>
        </RunDrawer>
      ) : null}
      {salary ? (
        <Suspense fallback={null}>
          <SalaryStop
            person={salary.person}
            month={run.month}
            resume={salary.held}
            onClose={() => setSalary(null)}
            onDone={(message) => {
              setSalary(null);
              // Paid again from the list of the left-out people: the list is of the last calculation, the message is not.
              // Said even when that list was open: it closes with this.
              setPanel(null);
              if (panel) saidNow(message);
              void reread(message);
            }}
          />
        </Suspense>
      ) : null}
      {editingSalary ? (
        <Suspense fallback={null}>
          <EditSalary
            person={editingSalary}
            run={run}
            onClose={(unsure) => {
              setEditingSalary(null);
              if (unsure) void reread(null);
            }}
            onSaved={(message, newSalary) => {
              if (newSalary) setNewSalaries((prev) => ({ after: run.calculated_at, ids: new Set([...(prev.after === run.calculated_at ? prev.ids : []), editingSalary.id]) }));
              setEditingSalary(null);
              void reread(message);
            }}
            onStale={() => void reread(null)}
          />
        </Suspense>
      ) : null}
      {makingBankFile ? (
        <Suspense fallback={null}>
          <BankFileDialog run={run} onClose={() => setMakingBankFile(false)} />
        </Suspense>
      ) : null}
      {uploading ? (
        <EntryFileDialog
          run={run}
          onClose={fileClosed}
          onCalculate={() => {
            setUploading(false);
            // If calculating fails, the bar still says which items are not in the numbers.
            void refreshEntries();
            void calculate();
          }}
        />
      ) : null}
      {toast}
    </LegalHintsProvider>
    </RunPeopleContext>
  );
}

/** The address with or without the report; whom the table shows stays in it. */
const searchWith = (search: string, report: boolean) => {
  const rest = search.replace(/^\?/, '').split('&').filter((part) => part && part.split('=')[0] !== 'report');
  const all = report ? [...rest, 'report'] : rest;
  return all.length > 0 ? `?${all.join('&')}` : '';
};

/** The report is a place of its own (`?report`): it can be sent as a link, and Back closes it with the page as it was. */
function useReportInUrl(runId: string) {
  const isOpen = new URLSearchParams(useLocationSearch()).has('report');
  const opened = useRef(false);
  return {
    isOpen,
    open: () => {
      opened.current = true;
      navigate(`${PAYROLL_PATHS.run(runId)}${searchWith(window.location.search, true)}`);
    },
    close: () => {
      // Opened from this page: its own step in the history goes. By a link: there is no page before it to go back to.
      if (opened.current) window.history.back();
      else navigate(`${PAYROLL_PATHS.run(runId)}${searchWith(window.location.search, false)}`, { replace: true });
      opened.current = false;
    },
    /** There is no report to open. */
    drop: () => {
      opened.current = false;
      navigate(`${PAYROLL_PATHS.run(runId)}${searchWith(window.location.search, false)}`, { replace: true });
    },
  };
}

/** The employees of the run and, from their rows, the dialog that adds to one of them (T-0197). */
function EmployeesSection({
  month,
  data,
  tableView,
  changedEntries,
  warned,
  onWarnedOnly,
  chosen,
  onChosen,
  onEndSelecting,
  onUpload,
  onSaid,
  onReport,
  onBankFile,
}: {
  month: RunMonth;
  data: RunData;
  tableView: ReturnType<typeof useTableView>;
  changedEntries: readonly ChangedEntry[];
  warned: { on: boolean; turn: number };
  onWarnedOnly: (on: boolean) => void;
  chosen: Chosen;
  onChosen: (next: Chosen) => void;
  /** Null = nobody is choosing people. */
  onEndSelecting: (() => void) | null;
  onUpload: () => void;
  onSaid: (message: string) => void;
  onReport: (() => void) | null;
  onBankFile: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  /** When the amount shows and when it enters the net; outside the run it never does. */
  const entersOf = (pays: EntryPays) =>
    t(pays === 'UNKNOWN' ? 'row.month' : pays === 'OUTSIDE' ? 'row.outside' : run.status === 'DRAFT' ? 'row.entersDraft' : 'row.entersCalculated', { month: monthLabel(run.month) });
  const { run, entries, items, editable } = month;
  const [adding, setAdding] = useState<{ kind: EntryKind; employeeId: string; name: string; item?: Parameters<AddEntry>[1] } | null>(null);
  const [addingMany, setAddingMany] = useState<EntryKind | null>(null);
  const picking: Picking = { chosen, onChosen, onAddMany: editable ? setAddingMany : null, onEnd: onEndSelecting };
  const [showing, setShowing] = useState<{ kind: EntryKind; employeeId: string; name: string } | null>(null);
  const onShow: ShowFor = (employeeId, name) => (kind) => setShowing({ kind, employeeId, name });
  const { payslips } = data;
  const codeOf = (id: string) => (payslips.status === 'ready' ? payslips.data.payslips.find((one) => one.employee_id === id)?.employee_code : undefined) ?? '';
  const onAdd: AddFor = editable ? (employeeId, name) => (kind, item) => setAdding({ kind, employeeId, name, item }) : null;
  return (
    <>
      {entries.state.status === 'failed' ? (
        <RunLine tone="warning" className="mb-4" actions={<LineButton onClick={entries.reload}>{t('approval.retry')}</LineButton>}>
          {t('row.entriesFailed')}
        </RunLine>
      ) : null}
      {run.last_entry_file ? <LastEntryFile run={run} file={run.last_entry_file} onUpload={editable ? onUpload : null} /> : null}
      {run.calculated_at ? (
        <EmployeesTable key={warned.turn} warningsOnly={warned.on} onWarningsOnly={onWarnedOnly} month={month} data={data} tableView={tableView} changedEntries={changedEntries} onShow={onShow} onAdd={onAdd} onUpload={editable ? onUpload : null} onSaid={onSaid} onReport={onReport} onBankFile={onBankFile} picking={picking} />
      ) : (
        <DraftTable month={month} onShow={onShow} onAdd={onAdd} onUpload={onUpload} picking={picking} />
      )}
      {showing ? (
        <CellEntriesDialog
          {...showing}
          usualHour={payslips.status === 'ready' && byUsualHour(payslips.data.payslips.find((one) => one.employee_id === showing.employeeId))}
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
          name={adding.name}
          drawer
          item={adding.item && { ...adding.item, whose: <Whose name={adding.name} code={codeOf(adding.employeeId)} /> }}
          title={(kind) => (adding.item ? t('drawer.addTitle', { item: adding.item.label }) : t(`row.title.${kind}`, { name: adding.name }))}
          description={adding.item ? undefined : entersOf}
          submitLabel={(kind) => t(adding.item ? 'drawer.add' : `add.save.${kind}`)}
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
          description={entersOf}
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

/** Whose amount is entered, over the form. */
function Whose({ name, code }: { name: string; code: string }) {
  return (
    <div>
      <p className="font-semibold wrap-anywhere">{name}</p>
      <p className="text-sm text-muted-foreground">
        <bdi dir="ltr">{code}</bdi>
      </p>
    </div>
  );
}

// --- one-off entries ------------------------------------------------------------------------------

/** Every entry of the month in one list. */
function EntriesPanel({ month, onUpload }: { month: RunMonth; onUpload: () => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const { run, entries, items, editable, isNew } = month;
  const directory = useRunDirectory({ activeOnly: true });
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [editing, setEditing] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  const sectionRef = useRef<HTMLElement>(null);
  const lineLabel = useLineLabel();
  const mayPick = usePermissions().can(PERMISSION.employeeRead) || directory.pickable.length > 0;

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
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={onUpload}>
              <UploadIcon aria-hidden="true" />
              {t('runPage.table.upload')}
            </Button>
            {/* Somebody is chosen from the employee list, or else from the people of the calculated run. */}
            {mayPick ? (
              <Button type="button" className="max-md:h-11" onClick={() => setAdding(true)}>
                <PlusIcon aria-hidden="true" />
                {t('entries.add')}
              </Button>
            ) : null}
          </div>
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
                    {lineLabel(entry)} <OutsideMark entry={entry} />
                    {isNew(entry) ? null : <CorrectedNote entry={entry} stale={run.needs_recalculation} />}
                    <LegalHint entry={entry} />
                    <TripTwiceHint entry={entry} />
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
          employees={directory.pickable}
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
          name={nameOf(editing.employee_id)}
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
          name={nameOf(removing.employee_id)}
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
