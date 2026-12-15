import {
  CalculatorIcon,
  DownloadIcon,
  FileSpreadsheetIcon,
  LockIcon,
  PlusIcon,
  SendIcon,
  Trash2Icon,
  TriangleAlertIcon,
  UsersIcon,
} from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, CheckboxField, FilterTabs, FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { REPORT_PATHS } from '@/modules/reports/paths';
import { filtersQuery } from '@/modules/reports/reportsModel';
import { EmployeeSelect, useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import { CarriedForwardNote } from './CarriedForward';
import { PAYROLL_PATHS } from './paths';
import { PAYROLL_MAX_PAGE, callDelete, payrollApi } from './payrollApi';
import {
  EMPTY_ENTRY,
  ENTRY_TYPES,
  type EntryErrors,
  type EntryValues,
  actionsFor,
  carriedOf,
  carriedTotal,
  comparisonByEmployee,
  downloadText,
  formatHours,
  isChanged,
  isOtherEntryCode,
  notPricedInRun,
  payslipColumns,
  serverErrors,
  validateEntry,
} from './payrollModel';
import {
  type ComparisonItem,
  ENTRY_KINDS,
  type PayrollRun,
  type Payslip,
  type RunComparison,
  type RunEntry,
  type WpsFile,
} from './payrollTypes';
import { RunStatusBadge, RunSteps, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities, useLineLabel } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

type Tab = 'employees' | 'entries';

/** The payroll report (Reports → Payroll: names + net, print, Excel) needs its own permission. */
const PAYROLL_REPORT_READ = 'reports.payroll.read';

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
        {current.calculated_at && permissions.can(PAYROLL_REPORT_READ) ? (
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
      <RunActions run={current} onChanged={changed} />
      <RunTotals run={current} version={version} />
      {current.warning_count > 0 ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('run.warnings', { n: current.warning_count })}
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
        <EntriesPanel run={current} onChanged={() => setNotice(t('entries.recalcHint'))} />
      )}
    </>
  );
}

// --- actions ---------------------------------------------------------------------------------------

function RunActions({
  run,
  onChanged,
}: {
  run: PayrollRun;
  onChanged: (next: PayrollRun, message: string | null, reloadTables: boolean) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const actions = actionsFor(run.status);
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

  async function act(name: 'calculate' | 'review') {
    setBusy(name);
    setFailure(null);
    const outcome = await callApi(() => (name === 'calculate' ? payrollApi.calculate(client, run.id) : payrollApi.review(client, run.id)));
    setBusy(null);
    if (!outcome.ok) return setFailure(outcome.failure);
    if (name === 'calculate') setRefusal(null);
    onChanged(outcome.data, t(name === 'calculate' ? 'run.done.calculated' : 'run.done.reviewed'), name === 'calculate');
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
      <Button key="calc" type="button" variant={run.status === 'DRAFT' ? 'default' : 'outline'} disabled={!!busy} onClick={() => void act('calculate')}>
        <CalculatorIcon aria-hidden="true" />
        {busy === 'calculate' ? t('run.calculating') : run.status === 'DRAFT' ? t('run.calculate') : t('run.recalculate')}
      </Button>
    ) : null,
    actions.includes('review') && mayManage ? (
      <Button key="review" type="button" disabled={!!busy} onClick={() => void act('review')}>
        <SendIcon aria-hidden="true" />
        {busy === 'review' ? t('run.sending') : t('run.review')}
      </Button>
    ) : null,
    actions.includes('lock') && permissions.can(PERMISSION.payrollRunLock) ? (
      <Button key="lock" type="button" disabled={!!busy} onClick={() => setConfirmLock(true)}>
        <LockIcon aria-hidden="true" />
        {t('run.lock')}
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
      {run.status === 'REVIEWED' ? (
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
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {refusal ? (
        <InlineMessage tone="warning" role="alert">
          {refusal.penalties ? <p>{t('lock.penaltiesChanged', { employees: refusal.penalties.join('، ') || '—' })}</p> : null}
          {refusal.loans ? <p>{t('lock.loansChanged', { employees: refusal.loans.join('، ') || '—' })}</p> : null}
          {mayManage ? (
            <Button type="button" size="sm" className="mt-2" disabled={!!busy} onClick={() => void act('calculate')}>
              <CalculatorIcon aria-hidden="true" />
              {busy === 'calculate' ? t('run.calculating') : t('lock.recalculateNow')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {buttons.length > 0 ? <div className="flex flex-wrap gap-2">{buttons}</div> : null}
      {wps ? <WpsResult file={wps} /> : null}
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

function EmployeesTable({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const payslips = useAllPayslips(run.id, !!run.calculated_at);
  const comparison = useComparison(run, 0);
  const [query, setQuery] = useState('');
  const [changedOnly, setChangedOnly] = useState(false);
  const [warningsOnly, setWarningsOnly] = useState(false);

  if (!run.calculated_at) {
    return <EmptyState icon={CalculatorIcon} title={t('table.notCalculatedTitle')} description={t('table.notCalculated')} />;
  }
  if (payslips.state.status === 'loading') return <LoadingState lines={8} />;
  if (payslips.state.status === 'failed') return <ApiFailureState failure={payslips.state.failure} onRetry={payslips.reload} />;

  const diffs = comparisonByEmployee(comparison.state.status === 'ready' ? comparison.state.data.items : undefined);
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const needle = query.trim().toLowerCase();
  const rows = payslips.state.data
    .map((payslip) => ({ payslip, columns: payslipColumns(payslip), diff: diffs.get(payslip.employee_id), name: nameOf(payslip.employee_id) }))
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
      {rows.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={moneyClasses}>{t('col.basic')}</th>
                <th scope="col" className={moneyClasses}>{t('col.allowances')}</th>
                <th scope="col" className={moneyClasses}>{t('col.overtime')}</th>
                <th scope="col" className={moneyClasses}>{t('col.deductions')}</th>
                <th scope="col" className={moneyClasses}>{t('col.gosi')}</th>
                <th scope="col" className={moneyClasses}>{t('col.net')}</th>
                <th scope="col" className={moneyClasses}>{t('col.diff')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ payslip, columns, diff, name }) => {
                const highlighted = isChanged(diff);
                return (
                  <tr key={payslip.id} className={`border-t border-border ${highlighted ? 'bg-warning-bg' : ''}`}>
                    <th scope="row" className={thClasses}>
                      <Link href={PAYROLL_PATHS.payslip(run.id, payslip.employee_id)} className="text-primary underline-offset-4 hover:underline">
                        {name}
                      </Link>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <bdi dir="ltr" className="font-mono">{payslip.employee_code}</bdi>
                        {payslip.warnings.length > 0 ? (
                          <span className="ms-2 inline-flex items-center gap-1 text-warning-fg">
                            <TriangleAlertIcon className="size-3.5" aria-hidden="true" />
                            {t('table.hasWarnings', { n: payslip.warnings.length })}
                          </span>
                        ) : null}
                      </span>
                      <CarriedForwardNote lines={carriedOf(payslip)} />
                    </th>
                    <td className={moneyClasses}><Sar halalas={columns.basic} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.allowances} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.overtime} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.deductions} /></td>
                    <td className={moneyClasses}><Sar halalas={columns.gosi} /></td>
                    <td className={`${moneyClasses} font-semibold`}><Sar halalas={columns.net} /></td>
                    <td className={moneyClasses}>
                      <DiffCell diff={diff} />
                    </td>
                  </tr>
                );
              })}
            </tbody>
            <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                <th scope="row" className={thClasses}>{t('table.total')}</th>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.basic)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.allowances)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.overtime)} /></td>
                <td className={moneyClasses}><Sar halalas={sum((c) => c.deductions)} /></td>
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
function DiffCell({ diff }: { diff: ComparisonItem | undefined }) {
  const { t } = usePayrollTranslation();
  if (!diff) return <span className="text-muted-foreground">—</span>;
  if (diff.change === 'NEW') {
    return (
      <Badge tone="info" icon={PlusIcon}>
        {t('diff.NEW')}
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

function EntriesPanel({ run, onChanged }: { run: PayrollRun; onChanged: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const entries = useApiLoad(() => payrollApi.listEntries(client, run.id), [client, run.id]);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const editable = actionsFor(run.status).includes('entries') && permissions.can(PERMISSION.payrollRunManage);
  const lineLabel = useLineLabel();

  async function remove(entry: RunEntry) {
    setRemoving(entry.id);
    setFailure(null);
    const outcome = await callDelete(() => payrollApi.deleteEntry(client, run.id, entry.id));
    setRemoving(null);
    if (!outcome.ok && outcome.failure.code !== 'NOT_FOUND') return setFailure(outcome.failure);
    if (entries.state.status === 'ready') entries.setData({ items: entries.state.data.items.filter((item) => item.id !== entry.id) });
    onChanged();
  }

  if (entries.state.status === 'loading') return <LoadingState lines={4} />;
  if (entries.state.status === 'failed') return <ApiFailureState failure={entries.state.failure} onRetry={entries.reload} />;
  const items = entries.state.data.items;
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const caption = t('entries.caption');

  return (
    <section aria-label={t('run.tab.entries')}>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">{editable ? t('entries.hint') : t('entries.readOnly')}</p>
        {editable ? (
          <Button type="button" onClick={() => setAdding(true)}>
            <PlusIcon aria-hidden="true" />
            {t('entries.add')}
          </Button>
        ) : null}
      </div>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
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
                {editable ? <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th> : null}
              </tr>
            </thead>
            <tbody>
              {items.map((entry) => (
                <tr key={entry.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{nameOf(entry.employee_id)}</th>
                  <td className={tdClasses}>{t(`kind.${entry.kind}`)}</td>
                  <td className={tdClasses}>{lineLabel(entry.code)}</td>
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
                  {editable ? (
                    <td className={tdClasses}>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        disabled={removing === entry.id}
                        onClick={() => void remove(entry)}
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
          onClose={() => setAdding(false)}
          onSaved={(entry) => {
            if (entries.state.status === 'ready') entries.setData({ items: [...entries.state.data.items, entry] });
            setAdding(false);
            onChanged();
          }}
        />
      ) : null}
    </section>
  );
}

function EntryDialog({
  run,
  employees,
  onClose,
  onSaved,
}: {
  run: PayrollRun;
  employees: Parameters<typeof EmployeeSelect>[0]['employees'];
  onClose: () => void;
  onSaved: (entry: RunEntry) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<EntryValues>(EMPTY_ENTRY);
  const [errors, setErrors] = useState<EntryErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = <K extends keyof EntryValues>(key: K, value: EntryValues[K]) => setValues((prev) => ({ ...prev, [key]: value }));
  const lineLabel = useLineLabel();

  async function submit() {
    const checked = validateEntry(values);
    setErrors(checked.errors);
    if (!checked.body) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.addEntry(client, run.id, checked.body!));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields = serverErrors(outcome.failure.details);
    if (Object.keys(fields).length > 0) {
      setErrors(fields as EntryErrors);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const overtime = values.kind === 'OVERTIME';
  const other = !overtime && isOtherEntryCode(values.code);
  const types: readonly string[] = values.kind === 'OVERTIME' ? [] : ENTRY_TYPES[values.kind];
  return (
    <FormDialog
      title={t('entries.addTitle')}
      description={t('entries.addHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('col.employee')} required error={errors.employee_id ? t(errors.employee_id) : undefined}>
        {(control) => (
          <EmployeeSelect
            control={control}
            employees={employees}
            value={values.employee_id}
            onChange={(id) => set('employee_id', id)}
            placeholder={t('entries.pickEmployee')}
          />
        )}
      </Field>
      <Field label={t('entries.kindLabel')} required>
        {(control) => (
          <Select
            {...control}
            value={values.kind}
            // Another kind has other types: the chosen type is cleared.
            onChange={(event) => setValues((prev) => ({ ...prev, kind: event.target.value as EntryValues['kind'], code: '' }))}
          >
            {ENTRY_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {t(`kind.${kind}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {!overtime ? (
        <Field label={t('entries.typeLabel')} required error={errors.code ? t(errors.code) : undefined}>
          {(control) => (
            <Select {...control} value={values.code} onChange={(event) => set('code', event.target.value)}>
              <option value="">{t('entries.pickType')}</option>
              {types.map((code) => (
                <option key={code} value={code}>
                  {lineLabel(code)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      {overtime ? (
        <Field label={t('entries.hoursLabel')} hint={t('entries.hoursHint')} required error={errors.hours ? t(errors.hours) : undefined}>
          {(control) => <Input {...control} inputMode="numeric" dir="ltr" value={values.hours} onChange={(event) => set('hours', event.target.value)} />}
        </Field>
      ) : (
        <Field label={t('entries.amountLabel')} hint={t('entries.amountHint')} required error={errors.amount ? t(errors.amount) : undefined}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
        </Field>
      )}
      <Field
        label={t('col.note')}
        hint={other ? t('entries.noteOtherHint') : t('entries.noteHint')}
        required={other}
        error={errors.note ? t(errors.note) : undefined}
      >
        {(control) => <Input {...control} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
    </FormDialog>
  );
}
