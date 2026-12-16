import {
  CalculatorIcon,
  ChevronDownIcon,
  ClipboardListIcon,
  DownloadIcon,
  FileSpreadsheetIcon,
  LockIcon,
  PlusIcon,
  SendIcon,
  Trash2Icon,
  TriangleAlertIcon,
  UsersIcon,
} from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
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
import { DeleteEntryDialog, EntryDialog } from './EntryDialog';
import { EntryFilesButton, EntryFilesDialog } from './EntryFiles';
import { PAYROLL_PATHS } from './paths';
import { ReturnNotice, useRunReturn } from './ReturnedRun';
import { PAYROLL_MAX_PAGE, payrollApi } from './payrollApi';
import {
  actionsFor,
  carriedOf,
  carriedTotal,
  comparisonByEmployee,
  distinctLabels,
  downloadText,
  formatHours,
  type ItemGroup,
  isChanged,
  itemAmounts,
  itemColumns,
  itemKey,
  notPricedInRun,
  payslipColumns,
} from './payrollModel';
import {
  type ComparisonItem,
  type PayrollRun,
  type Payslip,
  type RunComparison,
  type RunEntry,
  type WpsFile,
} from './payrollTypes';
import {
  PhoneNet,
  RecalculateNotice,
  RunStatusBadge,
  RunSteps,
  Sar,
  moneyClasses,
  tdClasses,
  thClasses,
  useLegalEntities,
  useLineLabel,
} from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

type Tab = 'employees' | 'entries';

/** `/payroll/runs/<id>` — one run: progress, totals, actions by status, the table per employee, one-off entries. */
export function PayrollRunPage({ runId }: { runId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  const entities = useLegalEntities();
  const monthLabel = useMonthLabel();
  const permissions = usePermissions();
  const [tab, setTab] = useState<Tab>('employees');
  // Bumped after an action that changes the numbers (calculate): the tables reload.
  const [version, setVersion] = useState(0);
  const [notice, setNotice] = useState<string | null>(null);

  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  const current = run.state.data;

  function changed(next: PayrollRun, message: string | null, reloadTables: boolean) {
    run.setData(next);
    setNotice(message);
    if (reloadTables) setVersion((n) => n + 1);
  }

  /** Entries changed, or the run closed meanwhile: its status and recalculation flag come from the server. */
  async function reread(message: string | null) {
    setNotice(message);
    const fresh = await callApi(() => payrollApi.getRun(client, runId));
    if (fresh.ok) run.setData(fresh.data);
    // After a change the old recalculation flag must not stay on screen; after a refusal the open form must.
    else if (message) run.reload();
  }

  return (
    <>
      <PageHeader
        title={t('run.title', { month: monthLabel(current.month) })}
        subtitle={
          <span className="inline-flex flex-wrap items-center gap-2">
            {entities.name(current.legal_entity_id)}
            <RunStatusBadge status={current.status} />
          </span>
        }
      />
      <p className="mb-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
        {current.calculated_at && permissions.can(PERMISSION.payrollReportRead) ? (
          <Link
            href={`${REPORT_PATHS.report('PAYROLL')}${filtersQuery({ legal_entity_id: current.legal_entity_id, run_id: current.id })}`}
            className="inline-flex items-center gap-1 text-primary underline-offset-4 hover:underline"
          >
            <FileSpreadsheetIcon className="size-4" aria-hidden="true" />
            {t('run.report')}
          </Link>
        ) : null}
      </p>
      <RunSteps run={current} />
      <Notice text={notice} />
      <RunActions run={current} entityName={entities.name(current.legal_entity_id)} onChanged={changed} />
      <RunTotals run={current} version={version} />
      {current.warning_count > 0 ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t(actionsFor(current.status).includes('entries') ? 'run.openWarnings' : 'run.keptWarnings', { count: current.warning_count })}
        </InlineMessage>
      ) : null}
      <FilterTabs<Tab>
        label={t('run.sections')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'employees', label: t('run.tab.employees') },
          { key: 'entries', label: t('run.tab.entries') },
        ]}
      />
      {tab === 'employees' ? (
        <EmployeesTable key={version} run={current} />
      ) : (
        <EntriesPanel run={current} onChanged={(message) => void reread(message)} onStale={() => void reread(null)} />
      )}
    </>
  );
}

// --- actions ---------------------------------------------------------------------------------------

function RunActions({
  run,
  entityName,
  onChanged,
}: {
  run: PayrollRun;
  entityName: string;
  onChanged: (next: PayrollRun, message: string | null, reloadTables: boolean) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const returned = useRunReturn(run);
  // Returned, but the run did not open by itself: calculating opens it (T-0185).
  const stuck = run.status === 'REVIEWED' && returned.kind === 'returned';
  const actions: ReturnType<typeof actionsFor> = stuck ? ['calculate'] : actionsFor(run.status);
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [confirmLock, setConfirmLock] = useState(false);
  const [lockFailure, setLockFailure] = useState<ApiFailure | null>(null);
  const [wps, setWps] = useState<WpsFile | null>(null);
  /**
   * The lock was refused because the inputs changed after the calculation (employee codes):
   * an objection (T-0140, PENALTIES_CHANGED) and/or a loan installment (T-0164, LOANS_CHANGED).
   */
  const [refusal, setRefusal] = useState<LockRefusal | null>(null);
  const [confirmSend, setConfirmSend] = useState(false);
  const [sendFailure, setSendFailure] = useState<ApiFailure | null>(null);
  /** Counts "send for approval" refused because entries changed (T-0168): each refusal takes the focus (T-0184). */
  const [sendRefused, setSendRefused] = useState(0);
  const refusedRef = useRef<HTMLDivElement>(null);
  const monthLabel = useMonthLabel();
  useEffect(() => {
    if (sendRefused > 0) refusedRef.current?.focus();
  }, [sendRefused]);

  function recalculated() {
    setRefusal(null);
    setSendRefused(0);
  }

  async function calculate() {
    setBusy('calculate');
    setFailure(null);
    const outcome = await callApi(() => payrollApi.calculate(client, run.id));
    setBusy(null);
    if (!outcome.ok) return setFailure(outcome.failure);
    recalculated();
    onChanged(outcome.data, t('run.done.calculated'), true);
  }

  function askSend() {
    setSendFailure(null);
    // Known to be refused: say so here instead of asking first.
    if (run.needs_recalculation) return setSendRefused((n) => n + 1);
    setConfirmSend(true);
  }

  async function send() {
    setBusy('review');
    setSendFailure(null);
    const outcome = await callApi(() => payrollApi.review(client, run.id));
    setBusy(null);
    if (!outcome.ok) {
      if (!outcome.failure.details.some((detail) => detail.field === 'run' && detail.code === 'ENTRIES_CHANGED')) {
        setSendFailure(outcome.failure);
        return false;
      }
      setConfirmSend(false);
      setRefusal(null);
      onChanged({ ...run, needs_recalculation: true }, null, false);
      setSendRefused((n) => n + 1);
      return false;
    }
    setConfirmSend(false);
    setSendRefused(0);
    onChanged(outcome.data, t('run.done.reviewed'), false);
    return false;
  }

  async function lock() {
    setBusy('lock');
    setLockFailure(null);
    const outcome = await callApi(() => payrollApi.lock(client, run.id));
    setBusy(null);
    if (!outcome.ok) {
      const refused = lockRefusalOf(outcome.failure);
      if (refused) {
        // The server put the run back to CALCULATED: close the dialog, say what to do next and
        // show the run's real status (read again; the page keeps its place, no full reload).
        setConfirmLock(false);
        setRefusal(refused);
        const fresh = await callApi(() => payrollApi.getRun(client, run.id));
        if (fresh.ok) onChanged(fresh.data, null, false);
        return false;
      }
      setLockFailure(outcome.failure);
      return false;
    }
    setConfirmLock(false);
    onChanged(outcome.data, t('run.done.locked'), false);
    return false;
  }

  async function downloadWps() {
    setBusy('wps');
    setFailure(null);
    const outcome = await callApi(() => payrollApi.wpsFile(client, run.id));
    setBusy(null);
    if (!outcome.ok) return setFailure(outcome.failure);
    downloadText(outcome.data.file_name, outcome.data.content, `${outcome.data.content_type || 'text/csv'};charset=utf-8`);
    setWps(outcome.data);
  }

  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  const buttons = [
    actions.includes('calculate') && mayManage ? (
      <Button key="calc" type="button" variant={run.status === 'DRAFT' ? 'default' : 'outline'} disabled={!!busy} onClick={() => void calculate()}>
        <CalculatorIcon aria-hidden="true" />
        {busy === 'calculate' ? t('run.calculating') : run.status === 'DRAFT' ? t('run.calculate') : t('run.recalculate')}
      </Button>
    ) : null,
    actions.includes('review') && mayManage ? (
      <Button key="review" type="button" disabled={!!busy} onClick={askSend}>
        <SendIcon aria-hidden="true" />
        {t('run.review')}
      </Button>
    ) : null,
    actions.includes('lock') && permissions.can(PERMISSION.payrollRunLock) ? (
      <Button key="lock" type="button" disabled={!!busy} onClick={() => setConfirmLock(true)}>
        <LockIcon aria-hidden="true" />
        {t('run.lock')}
      </Button>
    ) : null,
    actions.includes('handover') && permissions.can(PERMISSION.payrollRunRead) && permissions.can(PERMISSION.payrollReportRead) ? (
      <Button key="handover" asChild variant="outline">
        <Link href={PAYROLL_PATHS.handover(run.id)}>
          <ClipboardListIcon aria-hidden="true" />
          {t('hs.title')}
        </Link>
      </Button>
    ) : null,
    actions.includes('wps') && permissions.can(PERMISSION.payrollRunExport) ? (
      <Button key="wps" type="button" variant="outline" disabled={!!busy} onClick={() => void downloadWps()}>
        <DownloadIcon aria-hidden="true" />
        {busy === 'wps' ? t('run.preparing') : t('run.wps')}
      </Button>
    ) : null,
  ].filter(Boolean);

  return (
    <section aria-label={t('run.actions')} className="mb-6 flex flex-col gap-3">
      <ReturnNotice run={run} returned={returned} mayManage={mayManage} />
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
      {run.status === 'LOCKED' ? (
        <InlineMessage tone="info" role="status">
          {t('run.lockedNote')}
        </InlineMessage>
      ) : null}
      {run.status === 'CALCULATED' ? <p className="text-sm text-muted-foreground">{t('run.reviewHint')}</p> : null}
      {refusal ? (
        <InlineMessage tone="warning" role="alert">
          {refusal.penalties ? <p>{t('lock.penaltiesChanged', { employees: refusal.penalties.join('، ') || '—' })}</p> : null}
          {refusal.loans ? <p>{t('lock.loansChanged', { employees: refusal.loans.join('، ') || '—' })}</p> : null}
          {mayManage ? (
            <Button type="button" size="sm" className="mt-2" disabled={!!busy} onClick={() => void calculate()}>
              <CalculatorIcon aria-hidden="true" />
              {busy === 'calculate' ? t('run.calculating') : t('lock.recalculateNow')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {run.needs_recalculation && !refusal ? (
        <RecalculateNotice
          run={run}
          mayManage={mayManage}
          onRecalculated={(next) => {
            recalculated();
            onChanged(next, t('run.done.calculated'), true);
          }}
        />
      ) : null}
      {buttons.length > 0 ? <div className="flex flex-wrap gap-2">{buttons}</div> : null}
      {run.needs_recalculation && sendRefused > 0 ? (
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
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {wps ? <WpsResult file={wps} /> : null}
      {confirmSend ? (
        <FormDialog
          title={t('send.title')}
          description={t('send.description')}
          saving={busy === 'review'}
          failure={sendFailure}
          hasErrors={false}
          onClose={() => setConfirmSend(false)}
          onSubmit={send}
          submitLabel={t('send.confirm')}
        >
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
            <InlineMessage tone="warning">{t('run.openWarnings', { count: run.warning_count })}</InlineMessage>
          ) : null}
        </FormDialog>
      ) : null}
      {confirmLock ? (
        <FormDialog
          title={t('lock.title')}
          description={t('lock.description')}
          saving={busy === 'lock'}
          failure={lockFailure}
          hasErrors={false}
          onClose={() => setConfirmLock(false)}
          onSubmit={lock}
          submitLabel={t('lock.confirm')}
          submitVariant="destructive"
        >
          <ul className="list-disc ps-5 text-sm text-muted-foreground">
            <li>{t('lock.point1')}</li>
            <li>{t('lock.point2')}</li>
          </ul>
        </FormDialog>
      ) : null}
    </section>
  );
}

/** Why a lock was refused and the run went back to CALCULATED: employee codes per cause. */
export interface LockRefusal {
  /** PENALTIES_CHANGED (T-0140): employee:CODE / OBJECTION_CHANGED details. */
  penalties: string[] | null;
  /** LOANS_CHANGED (T-0164): employee:CODE / LOAN_CHANGED details. */
  loans: string[] | null;
}

function changedCodes(failure: ApiFailure, runCode: string, employeeCode: string): string[] | null {
  if (!failure.details.some((detail) => detail.field === 'run' && detail.code === runCode)) return null;
  return failure.details
    .filter((detail) => detail.code === employeeCode && detail.field.startsWith('employee:'))
    .map((detail) => detail.field.slice('employee:'.length));
}

/** A lock refused with PENALTIES_CHANGED and/or LOANS_CHANGED (one 409 may carry both); null for any other failure. */
export function lockRefusalOf(failure: ApiFailure): LockRefusal | null {
  const penalties = changedCodes(failure, 'PENALTIES_CHANGED', 'OBJECTION_CHANGED');
  const loans = changedCodes(failure, 'LOANS_CHANGED', 'LOAN_CHANGED');
  return penalties || loans ? { penalties, loans } : null;
}
/** What went into the downloaded bank file, and who was left out and why (by employee number only). */
function WpsResult({ file }: { file: WpsFile }) {
  const { t } = usePayrollTranslation();
  return (
    <div role="status" className="flex flex-col gap-2">
      <InlineMessage tone={file.skipped.length > 0 ? 'warning' : 'success'}>
        <p>
          {t('wps.done', { n: file.record_count })} <Sar halalas={file.total_amount} unit />
        </p>
        {file.skipped.length > 0 ? (
          <>
            <p className="mt-1">{t('wps.skipped', { n: file.skipped.length })}</p>
            <ul className="mt-1 list-disc ps-5">
              {file.skipped.map((item) => (
                <li key={item.employee_id}>
                  <bdi dir="ltr" className="font-mono">{item.employee_code}</bdi> — {t(`wps.reason.${item.reason}`)}
                </li>
              ))}
            </ul>
          </>
        ) : null}
      </InlineMessage>
    </div>
  );
}

// --- totals ----------------------------------------------------------------------------------------

function useComparison(run: PayrollRun, version: number) {
  const client = useApiClient();
  return useApiLoad<RunComparison>(
    () => payrollApi.comparison(client, run.id),
    [client, run.id, run.calculated_at, version],
  );
}

function RunTotals({ run, version }: { run: PayrollRun; version: number }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const comparison = useComparison(run, version);
  if (!run.calculated_at) {
    return (
      <InlineMessage tone="info" role="status" className="mb-6">
        {t('run.notCalculated')}
      </InlineMessage>
    );
  }
  const previous = comparison.state.status === 'ready' ? comparison.state.data : null;
  const tiles: Array<{ key: string; label: string; value: ReactNode }> = [
    { key: 'employees', label: t('totals.employees'), value: <span className="tabular-nums">{run.employee_count}</span> },
    { key: 'gross', label: t('totals.gross'), value: <Sar halalas={run.gross_total} unit /> },
    { key: 'deductions', label: t('totals.deductions'), value: <Sar halalas={run.deduction_total} unit /> },
    { key: 'net', label: t('totals.net'), value: <Sar halalas={run.net_total} unit /> },
    { key: 'employer', label: t('totals.employer'), value: <Sar halalas={run.employer_contribution_total} unit /> },
  ];
  return (
    <section aria-label={t('totals.label')} className="mb-6">
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-5">
        {tiles.map((tile) => (
          <div key={tile.key} className="rounded-card border border-border bg-card p-3">
            <dt className="text-xs text-muted-foreground">{tile.label}</dt>
            <dd className="mt-1 text-base font-semibold">{tile.value}</dd>
          </div>
        ))}
      </dl>
      {previous ? (
        <p className="mt-2 text-sm text-muted-foreground" role="status">
          {previous.previous_run_id
            ? t('totals.vsPrevious', { month: monthLabel(previous.previous_month) })
            : t('totals.noPrevious', { month: monthLabel(previous.previous_month) })}{' '}
          {previous.previous_run_id ? (
            <span className={previous.net_difference === 0 ? '' : 'font-semibold text-foreground'}>
              <Sar halalas={previous.net_difference} signed unit />
            </span>
          ) : null}
        </p>
      ) : null}
    </section>
  );
}

// --- the table per employee --------------------------------------------------------------------------

/** Every payslip of the run (pages of 200), so filters and totals cover the whole run. */
function useAllPayslips(runId: string, enabled: boolean) {
  const client = useApiClient();
  const [state, setState] = useState<LoadState<Payslip[]>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    setState({ status: 'loading' });
    void (async () => {
      const items: Payslip[] = [];
      let cursor: string | undefined;
      for (;;) {
        const outcome = await callApi(() => payrollApi.listPayslips(client, runId, { cursor, limit: PAYROLL_MAX_PAGE }));
        if (!active) return;
        if (!outcome.ok) return setState({ status: 'failed', failure: outcome.failure });
        items.push(...outcome.data.items);
        if (!outcome.data.page.has_more || !outcome.data.page.next_cursor) break;
        cursor = outcome.data.page.next_cursor;
      }
      setState({ status: 'ready', data: items });
    })();
    return () => {
      active = false;
    };
  }, [client, runId, enabled, attempt]);
  return { state, reload: () => setAttempt((n) => n + 1) };
}

/** An item column beside its total: quieter, and marked off by a line. */
const itemClasses = cn(moneyClasses, 'border-s border-border font-normal text-muted-foreground');

function EmployeesTable({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const payslips = useAllPayslips(run.id, !!run.calculated_at);
  const comparison = useComparison(run, 0);
  const client = useApiClient();
  // The order and the printed names of the items; the amounts come from the payslips themselves.
  const named = useApiLoad(() => payrollApi.columns(client, run.id), [client, run.id, run.calculated_at]);
  const printed = named.state.status === 'ready' ? named.state.data.columns : [];
  const lineLabel = useLineLabel(printed);
  const wide = useIsWide();
  const [opened, setOpened] = useState<Record<ItemGroup, boolean>>({ allowances: false, deductions: false });
  const [query, setQuery] = useState('');
  const [changedOnly, setChangedOnly] = useState(false);
  const [warningsOnly, setWarningsOnly] = useState(false);

  if (!run.calculated_at) {
    return <EmptyState icon={CalculatorIcon} title={t('table.notCalculatedTitle')} description={t('table.notCalculated')} />;
  }
  if (payslips.state.status === 'loading') return <LoadingState lines={8} />;
  if (payslips.state.status === 'failed') return <ApiFailureState failure={payslips.state.failure} onRetry={payslips.reload} />;

  // Without a run last month the server marks everybody as new: then there is nothing to compare with.
  const compared = comparison.state.status === 'ready' && comparison.state.data.previous_run_id ? comparison.state.data.items : undefined;
  const diffs = comparisonByEmployee(compared);
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const needle = query.trim().toLowerCase();
  const rows = payslips.state.data
    .map((payslip) => ({ payslip, columns: payslipColumns(payslip), amounts: itemAmounts(payslip), diff: diffs.get(payslip.employee_id), name: nameOf(payslip.employee_id) }))
    .filter(({ payslip, diff, name }) => {
      if (changedOnly && !isChanged(diff)) return false;
      if (warningsOnly && payslip.warnings.length === 0) return false;
      if (needle && !name.toLowerCase().includes(needle) && !payslip.employee_code.toLowerCase().includes(needle)) return false;
      return true;
    });
  const sum = (pickColumn: (c: (typeof rows)[number]['columns']) => number) => rows.reduce((total, row) => total + pickColumn(row.columns), 0);
  const caption = t('table.caption');
  const carriedLists = payslips.state.data.map(carriedOf).filter((lines) => lines.length > 0);
  const carriedCount = carriedLists.length;
  const carriedSum = carriedLists.reduce((total, lines) => total + carriedTotal(lines), 0);
  const notPriced = notPricedInRun(payslips.state.data);
  const noAttendance = payslips.state.data.some((payslip) => payslip.warnings.includes('NO_ATTENDANCE_RECORDED'));
  const items = itemColumns(payslips.state.data, printed);
  /** The item columns shown beside a total: none while it is closed, and never on a phone. */
  const shownItems = (group: ItemGroup) => {
    if (!wide || !opened[group]) return [];
    const labels = distinctLabels(items[group].map((item) => lineLabel(item)));
    return items[group].map((item, index) => ({ key: itemKey(item), label: labels[index]! }));
  };
  const open = { allowances: shownItems('allowances'), deductions: shownItems('deductions') };
  const anyOpen = open.allowances.length > 0 || open.deductions.length > 0;
  const sumItem = (key: string) => rows.reduce((total, row) => total + (row.amounts.get(key) ?? 0), 0);
  // With many columns the table scrolls sideways: the employee stays in view.
  const pinned = anyOpen ? 'sticky start-0 z-10 border-e border-border' : '';

  const groupHead = (group: ItemGroup) => (
    <>
      <th scope="col" className={moneyClasses}>
        {wide && items[group].length > 0 ? (
          <button
            type="button"
            aria-expanded={opened[group]}
            onClick={() => setOpened((prev) => ({ ...prev, [group]: !prev[group] }))}
            className="inline-flex items-center gap-1 rounded-input font-medium underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
          >
            {t(`col.${group}`)} <span className="sr-only">{t('table.byItem')}</span>
            <ChevronDownIcon className={cn('size-4', opened[group] && 'rotate-180')} aria-hidden="true" />
          </button>
        ) : (
          t(`col.${group}`)
        )}
      </th>
      {open[group].map((item) => (
        <th key={item.key} scope="col" className={itemClasses}>
          <span className="sr-only">{t(`table.itemOf.${group}`)}</span> {item.label}
        </th>
      ))}
    </>
  );

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end gap-4">
        <Field label={t('table.search')} className="min-w-60">
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <CheckboxField name="changed" label={t('table.changedOnly')} checked={changedOnly} onChange={setChangedOnly} />
        <CheckboxField name="warnings" label={t('table.warningsOnly')} checked={warningsOnly} onChange={setWarningsOnly} />
      </div>
      <p className="mb-2 text-sm text-muted-foreground" role="status">
        {t('table.count', { shown: rows.length, total: payslips.state.data.length })}
      </p>
      {carriedCount > 0 ? (
        <InlineMessage tone="info" className="mb-2">
          {t('carried.runSummary', { count: carriedCount })} <Sar halalas={carriedSum} unit />
        </InlineMessage>
      ) : null}
      {notPriced ? (
        <InlineMessage tone="warning" className="mb-2">
          {t('run.notPriced', { ...notPriced })}
        </InlineMessage>
      ) : null}
      {noAttendance ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          {t('warning.NO_ATTENDANCE_RECORDED')}
        </InlineMessage>
      ) : null}
      {wide && rows.length > 0 && (items.allowances.length > 0 || items.deductions.length > 0) ? (
        <p className="mb-2 text-sm text-muted-foreground">{t('table.openHint')}</p>
      ) : null}
      {anyOpen && named.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          <p>{t('table.namesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={named.reload}>
            {t('table.namesRetry')}
          </Button>
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={cn(thClasses, pinned, anyOpen && 'bg-muted')}>{t('col.employee')}</th>
                <th scope="col" className={moneyClasses}>{t('col.basic')}</th>
                {groupHead('allowances')}
                <th scope="col" className={moneyClasses}>{t('col.overtime')}</th>
                {groupHead('deductions')}
                <th scope="col" className={moneyClasses}>{t('col.gosi')}</th>
                <th scope="col" className={moneyClasses}>{t('col.net')}</th>
                <th scope="col" className={moneyClasses}>{t('col.diff')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ payslip, columns, amounts, diff, name }) => {
                const highlighted = isChanged(diff);
                const itemCells = (group: ItemGroup) =>
                  open[group].map((item) => {
                    const amount = amounts.get(item.key);
                    return (
                      <td key={item.key} className={itemClasses}>
                        {amount === undefined ? '—' : <Sar halalas={amount} />}
                      </td>
                    );
                  });
                return (
                  <tr key={payslip.id} className={`border-t border-border ${highlighted ? 'bg-warning-bg' : ''}`}>
                    <th scope="row" className={cn(thClasses, pinned, anyOpen && (highlighted ? 'bg-warning-bg' : 'bg-background'))}>
                      <Link href={PAYROLL_PATHS.payslip(run.id, payslip.employee_id)} className="text-primary underline-offset-4 hover:underline">
                        {name}
                      </Link>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <bdi dir="ltr" className="font-mono">{payslip.employee_code}</bdi>
                        {payslip.warnings.length > 0 ? (
                          <span className="ms-2 inline-flex items-center gap-1 text-warning-fg">
                            <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
                            {t('table.hasWarnings', { count: payslip.warnings.length })}
                          </span>
                        ) : null}
                      </span>
                      <PhoneNet halalas={columns.net} />
                      <CarriedForwardNote lines={carriedOf(payslip)} />
                    </th>
                    <td className={moneyClasses}><Sar halalas={columns.basic} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.allowances} /></td>
                    {itemCells('allowances')}
                    <td className={moneyClasses}><Sar halalas={columns.overtime} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.deductions} /></td>
                    {itemCells('deductions')}
                    <td className={moneyClasses}><Sar halalas={columns.gosi} /></td>
                    <td className={`${moneyClasses} font-semibold`}><Sar halalas={columns.net} /></td>
                    <td className={moneyClasses}>
                      <DiffCell diff={diff} joined={directory.byId.get(payslip.employee_id)?.hire_date?.slice(0, 7) === run.month} />
                    </td>
                  </tr>
                );
              })}
            </tbody>
            <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                <th scope="row" className={cn(thClasses, pinned, anyOpen && 'bg-background')}>{t('table.total')}</th>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.basic)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.allowances)} /></td>
                {open.allowances.map((item) => (
                  <td key={item.key} className={itemClasses}><Sar halalas={sumItem(item.key)} /></td>
                ))}
                <td className={moneyClasses}><Sar halalas={sum((c) => c.overtime)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.deductions)} /></td>
                {open.deductions.map((item) => (
                  <td key={item.key} className={itemClasses}><Sar halalas={sumItem(item.key)} /></td>
                ))}
                <td className={moneyClasses}><Sar halalas={sum((c) => c.gosi)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.net)} /></td>
                <td className={moneyClasses} />
              </tr>
            </tfoot>
          </table>
        </TableRegion>
      )}
    </>
  );
}

/** Net difference vs last month: the signed amount + a word (never colour alone). */
function DiffCell({ diff, joined }: { diff: ComparisonItem | undefined; /** Hired in this month: only then is he "new". */ joined: boolean }) {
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
      <Sar halalas={diff.net_difference} signed />{' '}
      <span className="sr-only">{diff.net_difference > 0 ? t('diff.up') : t('diff.down')}</span>
    </span>
  );
}

// --- one-off entries ------------------------------------------------------------------------------

function EntriesPanel({
  run,
  onChanged,
  onStale,
}: {
  run: PayrollRun;
  onChanged: (message: string) => void;
  /** The run is no longer open: the page reads its status again. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const entries = useApiLoad(() => payrollApi.listEntries(client, run.id), [client, run.id]);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  const sectionRef = useRef<HTMLElement>(null);
  const editable = actionsFor(run.status).includes('entries') && permissions.can(PERMISSION.payrollRunManage);
  const lineLabel = useLineLabel();

  if (entries.state.status === 'loading') return <LoadingState lines={4} />;
  if (entries.state.status === 'failed') return <ApiFailureState failure={entries.state.failure} onRetry={entries.reload} />;
  const items = entries.state.data.items;
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const caption = t('entries.caption');

  return (
    <section ref={sectionRef} tabIndex={-1} aria-label={t('run.tab.entries')} className="outline-none">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">{editable ? t('entries.hint') : t('entries.readOnly')}</p>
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
                  <td className={tdClasses}>{lineLabel(entry)}</td>
                  <td className={moneyClasses}>
                    {entry.kind === 'OVERTIME' && entry.overtime_minutes !== null ? (
                      t('entries.hours', { h: formatHours(entry.overtime_minutes) })
                    ) : entry.amount !== null ? (
                      <Sar halalas={entry.kind === 'DEDUCTION' ? -entry.amount : entry.amount} unit />
                    ) : (
                      '—'
                    )}
                  </td>
                  <td className={tdClasses}>{entry.note ?? '—'}</td>
                  <td className={tdClasses}>
                    {editable || entry.file_count > 0 ? (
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
              onStale();
            }
          }}
          onRefused={(refusal) => (refusal === 'closed' ? onStale() : undefined)}
          onSaved={(entry, now) => {
            entries.setData({ items: [...items, entry] });
            setAdding(false);
            onChanged(t(now.status === 'DRAFT' ? 'saved.draft' : 'saved.calculated'));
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
            void callApi(() => payrollApi.listEntries(client, run.id)).then((fresh) => (fresh.ok ? entries.setData(fresh.data) : undefined));
          }}
        />
      ) : null}
      {removing ? (
        <DeleteEntryDialog
          entry={removing}
          month={run.month}
          onClose={() => setRemoving(null)}
          onRefused={onStale}
          onDeleted={() => {
            entries.setData({ items: items.filter((item) => item.id !== removing.id) });
            setRemoving(null);
            onChanged(t('saved.deleted'));
            // The row's button is gone: focus stays in this section.
            requestAnimationFrame(() => sectionRef.current?.focus());
          }}
        />
      ) : null}
    </section>
  );
}
