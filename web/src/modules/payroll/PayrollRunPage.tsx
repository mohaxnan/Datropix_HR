import { ArrowLeftIcon, CalculatorIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type RefObject, Suspense, lazy, useRef, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import { RunDayRulesNote } from './calcSettings/calcSettingsUi';
import { CellEntriesDialog } from './CellEntriesDialog';
import { DeleteEntryDialog, EntryDialog } from './EntryDialog';
import { type EntryFileEnd, EntryFileSection } from './EntryFileDialog';
import { EntryFilesButton, EntryFilesDialog, hasFiles } from './EntryFiles';
import { EditEntryButton, EditEntryDialog } from './EntryList';
import { entryRefusalOf, isOpenRun } from './entryMonth';
import { RunExclusions, useRunExclusions } from './holds/RunExclusions';
import { type LateChanges, lateDifferences, lateNow } from './lateChanges';
import { LegalHint, LegalHintsNote, LegalHintsProvider } from './LegalHints';
import { NobodyToPayNote, usePayGroups } from './payGroups/PayGroupUi';
import { CarriedSalaries } from './payments/CarriedSalaries';
import { payrollApi } from './payrollApi';
import { actionsFor } from './payrollModel';
import type { EntryKind, PayrollRun, RunColumns, RunEntry } from './payrollTypes';
import { CorrectedNote, EntryValue, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities, useLineLabel } from './payrollUi';
import { runReturnOf, useRunRequest } from './ReturnedRun';
import { EmployeesTable } from './run/EmployeesTable';
import { DraftTable } from './run/DraftTable';
import { readPayslips } from './run/payslips';
import type { Picking } from './run/picking';
import { RunActions } from './run/RunActions';
import { RunDrawer } from './run/RunDrawer';
import { RunFigures } from './run/RunFigures';
import { DesignSwitch, LeftOutButton, RunHeader } from './run/RunHeader';
import type { RunMonth, ShowFor } from './run/runMonth';
import { RunStages } from './run/RunStages';
import { RunAttendanceDetails, RunWaitingDifferences, SheetOvertime } from './RunAttendanceBlock';
import { useRunAttendance } from './runAttendance';
import { type ChangedEntry, uncalculatedChanges, withDeleted, withEdited } from './runEntries';
import type { Chosen } from './RunSelection';
import { RunSummary, useRunSummary } from './RunSummary';
import { ClosedNote, UncalculatedBar } from './RunTableEntries';
import { useTableView } from './RunTableView';
import { HalfMoves, useHalfMoves } from './sending/HalfMoves';
import { SendingStops, useSendingStops } from './sending/SendingStops';
import { isTrial } from './trial/trialModel';
import { TrialRunNote } from './trial/TrialUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Only for a reopened run, and only with its right (T-0244 S2): its own chunk. */
const ReopenHistory = lazy(() => import('./reopen/ReopenHistory').then((module) => ({ default: module.ReopenHistory })));
/** Only for a skipped run (T-0244 S5): its own chunk. */
const SkippedRun = lazy(() => import('./skip/SkippedRun').then((module) => ({ default: module.SkippedRun })));
/** Only for a calculated run and a holder of payroll.run.export (T-0244 S9): its own chunk. */
const SummaryPdfButton = lazy(() => import('./trial/SummaryPdfButton').then((module) => ({ default: module.SummaryPdfButton })));
/** The Mudad pre-check (T-0244 S9a): its own chunk. */
const MudadCheckSection = lazy(() => import('./bankFile/MudadCheck').then((module) => ({ default: module.MudadCheckSection })));

/** The table per employee, or every entry of the month in one list. */
type Tab = 'employees' | 'entries';
type Panel = { kind: 'summary' | 'leftOut' } | { kind: 'attendance'; returnTo: RefObject<HTMLElement | null> };

/** `/payroll/runs/<id>` — one run: its stage, its figures, its next step, the table per employee, one-off entries. */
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
  // One answer for the figures and the table (T-0278 S2): they always belong to the same calculation.
  const columns = useApiLoad<RunColumns | null>(
    () => (run.calculated_at ? payrollApi.columns(client, run.id) : Promise.resolve({ data: null, response: new Response() })),
    [client, run.id, run.calculated_at],
  );
  const summary = useRunSummary(run);
  const exclusions = useRunExclusions(run);
  const tableView = useTableView();
  const { design } = tableView.view;
  const [panel, setPanel] = useState<Panel | null>(null);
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

  const entityName = entities.name(run.legal_entity_id);
  const outdated = open && changed;
  const mayExport = permissions.can(PERMISSION.payrollRunExport);
  const hasSummary = !!run.calculated_at && (mayExport || summary.problem !== 'hidden');
  const leftOutCount = exclusions.total;
  const readAgain = () => {
    void refreshEntries();
    void reread(null);
  };

  if (run.status === 'SKIPPED') {
    // A skipped month has no totals, tabs or stages (u831-6): what it is, the notice, and earlier reopenings.
    return (
      <>
        <RunHeader run={run} entityName={entityName} groups={payGroups.groups} />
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
    );
  }

  return (
    <LegalHintsProvider warnings={entries.state.status === 'ready' ? entries.state.data.legal_warnings : undefined}>
      <RunActions
        header={({ main, menu }) => (
          <>
            <RunHeader
              run={run}
              entityName={entityName}
              groups={payGroups.groups}
              actions={
                <>
                  {run.calculated_at ? <DesignSwitch design={design} onDesign={(next) => tableView.change({ ...tableView.view, design: next })} /> : null}
                  {design === 'new' && hasSummary ? (
                    <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setPanel({ kind: 'summary' })}>
                      {t('runPage.report')}
                    </Button>
                  ) : null}
                  {main}
                  {leftOutCount || exclusions.failed ? <LeftOutButton count={leftOutCount} onOpen={() => setPanel({ kind: 'leftOut' })} /> : null}
                  {menu}
                </>
              }
            />
            <RunStages run={run} attendance={attendance} onDetails={(returnTo) => setPanel({ kind: 'attendance', returnTo })} />
            {run.previous_month_skipped ? (
              <InlineMessage tone="info" className="mb-4">
                {t('skip.previousSkipped', { month: monthLabel(run.previous_month_skipped) })}
              </InlineMessage>
            ) : null}
            <Notice text={notice} />
            <TrialRunNote run={run} />
            <NobodyToPayNote run={run} />
            <RunDayRulesNote run={run} />
            <RunWaitingDifferences run={run} attendance={attendance} editable={open && mayManage && holdsAmountsRight} onRun={onRun} />
            <HalfMoves halves={halves} run={run} onEdited={edited} onDeleted={removed} onStale={readAgain} />
            <SendingStops halves={halves} stops={stops} run={run} entries={items} editable={open && mayEditAmounts} onEdited={edited} onDeleted={removed} onStale={readAgain} />
            {(run.reopen_count ?? 0) > 0 ? (
              <Suspense fallback={null}>
                <ReopenHistory run={run} />
              </Suspense>
            ) : null}
          </>
        )}
        stops={stops}
        run={run}
        returned={returned}
        request={request}
        entityName={entityName}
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
        outdated={outdated}
        calculateFailure={bar ? null : calculateFailure}
        onCalculate={() => void calculate()}
        onChanged={(next, message) => {
          onRun(next);
          setNotice(message);
        }}
      />
      {/* Above the figures and in none of them (spec 16 §6.3); read again with every new state of the run. */}
      <CarriedSalaries key={`${run.status}-${run.calculated_at ?? ''}`} run={run} className="mb-4" />
      {run.warning_count > 0 ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t(actionsFor(run.status).includes('entries') ? 'run.openWarnings' : 'run.keptWarnings', { count: run.warning_count })}
        </InlineMessage>
      ) : null}
      <LegalHintsNote items={items} onShow={tab === 'entries' ? null : () => setTab('entries')} />
      {isTrial(run) && open ? (
        <InlineMessage tone="info" className="mb-4">
          {t('trial.noEntries')}
        </InlineMessage>
      ) : returned.kind === 'loading' ? null : (
        <ClosedNote run={run} returned={returned} mayManage={mayManage} mayEdit={mayEditAmounts} />
      )}
      <RunFigures
        run={run}
        columns={columns.state}
        previous={summary.state.status === 'ready' ? (summary.state.data?.previous ?? null) : null}
        comparisonFailed={summary.problem === 'failed'}
        onCompareAgain={summary.reload}
        design={design}
        outdated={outdated}
        leftOut={leftOutCount ?? 0}
        onSummary={hasSummary ? () => setPanel({ kind: 'summary' }) : null}
        onNewer={() => void reread(null)}
      />
      <div ref={sectionsRef} tabIndex={-1} className="mb-4 flex scroll-mt-24 flex-wrap items-center justify-between gap-x-4 gap-y-2 outline-none">
        <h2 className="text-lg font-semibold">{tab === 'entries' ? t('run.tab.entries') : t(design === 'old' ? 'runPage.table.titleOld' : 'runPage.table.title')}</h2>
        <Button type="button" variant="ghost" className="max-md:h-11" onClick={() => setTab(tab === 'employees' ? 'entries' : 'employees')}>
          {t(tab === 'employees' ? 'run.tab.entries' : 'run.tab.employees')}
          <ArrowLeftIcon className="ltr:rotate-180" aria-hidden="true" />
        </Button>
      </div>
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
      {tab === 'employees' ? (
        <EmployeesSection month={month} columns={columns} exclusions={exclusions} tableView={tableView} changedEntries={changedEntries} chosen={chosen} onChosen={setChosen} />
      ) : (
        <>
          {attendance.state.status === 'ready' && attendance.state.data.overtime.length > 0 ? (
            <div className="mb-4">
              <SheetOvertime attendance={attendance.state.data} open />
            </div>
          ) : null}
          <EntriesPanel month={month} />
        </>
      )}
      {run.calculated_at && permissions.can(PERMISSION.payrollRunRead) ? (
        <div className="mt-8 empty:hidden">
          <Suspense fallback={null}>
            <MudadCheckSection key={`mudad-${run.calculated_at}`} run={run} outdated={outdated} />
          </Suspense>
        </div>
      ) : null}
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
      {panel?.kind === 'summary' ? (
        <RunDrawer title={t('runSummary.title')} description={t('runSummary.hint')} onClose={() => setPanel(null)}>
          {mayExport ? (
            <div className="flex flex-wrap gap-2">
              <Suspense fallback={null}>
                <SummaryPdfButton run={run} />
              </Suspense>
            </div>
          ) : null}
          <RunSummary summary={summary} outdated={outdated} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'leftOut' ? (
        <RunDrawer title={leftOutCount ? t('exclusions.title', { count: leftOutCount }) : t('exclusions.titleBare')} description={t('exclusions.lead')} onClose={() => setPanel(null)}>
          <RunExclusions run={run} exclusions={exclusions} outdated={outdated} />
        </RunDrawer>
      ) : null}
      {panel?.kind === 'attendance' ? (
        <RunDrawer title={t('runAttendance.title')} returnTo={panel.returnTo} onClose={() => setPanel(null)}>
          <RunAttendanceDetails run={run} attendance={attendance} editable={open && mayManage && holdsAmountsRight} onRun={onRun} />
        </RunDrawer>
      ) : null}
    </LegalHintsProvider>
  );
}

/** The employees of the run and, from their rows, the dialog that adds to one of them (T-0197). */
function EmployeesSection({
  month,
  columns,
  exclusions,
  tableView,
  changedEntries,
  chosen,
  onChosen,
}: {
  month: RunMonth;
  columns: ReturnType<typeof useApiLoad<RunColumns | null>>;
  exclusions: ReturnType<typeof useRunExclusions>;
  tableView: ReturnType<typeof useTableView>;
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
      {entries.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          <p>{t('row.entriesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={entries.reload}>
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {run.calculated_at ? (
        <EmployeesTable month={month} columns={columns} exclusions={exclusions} tableView={tableView} changedEntries={changedEntries} onShow={onShow} onAdd={onAdd} picking={picking} />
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
