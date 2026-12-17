import { DownloadIcon, FileSpreadsheetIcon, UsersIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { CheckboxField, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { reportsApi } from '@/modules/reports/reportsApi';
import { readFilters } from '@/modules/reports/reportsModel';
import { useUnitOptions } from '@/modules/reports/reportsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import {
  HANDOVER_MAX_CHOSEN,
  type HandoverChoice,
  type HandoverRow,
  type HandoverTotals,
  handoverBody,
  handoverRefusal,
  handoverTotals,
  searchRows,
} from './handoverModel';
import { useHandoverPick } from './handoverPick';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { PayrollRun } from './payrollTypes';
import { RunStatusBadge, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

const linkClasses = 'text-primary underline-offset-4 hover:underline';
const CHOICES: readonly HandoverChoice[] = ['all', 'dept', 'some'];

/** `/payroll/runs/<run>/handover` — who gets a salary, how much, and the sheet they sign (spec 14 §3). */
export function HandoverPage({ runId }: { runId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const entities = useLegalEntities();
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);

  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  const current = run.state.data;
  const ready = current.status === 'APPROVED' || current.status === 'LOCKED';

  async function rereadRun() {
    const fresh = await callApi(() => payrollApi.getRun(client, runId));
    if (fresh.ok) run.setData(fresh.data);
  }

  const backToRun = (
    <Link href={PAYROLL_PATHS.run(runId)} className={linkClasses}>
      {t('hs.openRun')}
    </Link>
  );
  return (
    <>
      <PageHeader
        title={`${t('hs.title')} · ${monthLabel(current.month)}`}
        subtitle={
          <span className="inline-flex flex-wrap items-center gap-2">
            {entities.name(current.legal_entity_id)}
            <RunStatusBadge status={current.status} />
          </span>
        }
      />
      <p className="mb-4 text-sm">{backToRun}</p>
      {ready ? (
        <Sheet run={current} onRunChanged={() => void rereadRun()} />
      ) : (
        <InlineMessage tone="info" role="status">
          {t('hs.notReady', { status: t(`status.${current.status}`) })}
        </InlineMessage>
      )}
    </>
  );
}

function Sheet({ run, onRunChanged }: { run: PayrollRun; onRunChanged: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { units } = useUnitOptions();
  const language = usePdfLanguage();
  const unit = readFilters(useLocationSearch()).org_unit_id;
  const picked = useHandoverPick(run.id);
  const [choice, setChoice] = useState<HandoverChoice>(picked ? 'some' : unit ? 'dept' : 'all');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set(picked));
  const [perEmployee, setPerEmployee] = useState(false);
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState<'pdf' | 'xlsx' | null>(null);
  const [done, setDone] = useState(false);
  const [problem, setProblem] = useState<{ text: string } | { failure: ApiFailure } | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const unitRef = useRef<HTMLDivElement>(null);

  const filterUnit = choice === 'dept' ? unit : undefined;
  const waitingForUnit = choice === 'dept' && !unit;
  const report = useApiLoad(
    () => reportsApi.payroll(client, { run_id: run.id, org_unit_id: filterUnit }),
    [client, run.id, filterUnit, run.status],
  );

  if (report.state.status === 'failed' && report.state.failure.kind === 'denied') return <ApiFailureState failure={report.state.failure} />;
  const rows = report.state.status === 'ready' && !waitingForUnit ? report.state.data.items : [];
  const onSheet = choice === 'some' ? rows.filter((row) => chosen.has(row.employee.id)) : rows;
  const totals = handoverTotals(onSheet);
  const shown = choice === 'some' ? searchRows(rows, query) : rows;

  /** Any change of who is on the sheet clears the result of the last file. */
  function reset() {
    setProblem(null);
    setDone(false);
  }

  function choose(next: HandoverChoice) {
    reset();
    setChoice(next);
    if (next !== 'dept' && unit) navigate(PAYROLL_PATHS.handover(run.id), { replace: true });
  }

  function toggle(ids: readonly string[], on: boolean) {
    reset();
    setChosen((prev) => {
      const next = new Set(prev);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }

  /** What stops the file before asking the server; moves focus to what is missing. */
  function missing(kind: 'pdf' | 'xlsx'): string | null {
    if (waitingForUnit) {
      unitRef.current?.querySelector('select')?.focus();
      return 'hs.pickDept';
    }
    if (choice === 'some' && onSheet.length === 0) {
      listRef.current?.focus();
      return 'hs.pick';
    }
    if (choice === 'some' && onSheet.length > HANDOVER_MAX_CHOSEN) return 'hs.maxChosen';
    if (onSheet.length === 0) return choice === 'dept' ? 'hs.emptyDept' : 'hs.empty';
    if (kind === 'pdf' && perEmployee && totals.withoutAmount === totals.count) return 'hs.noAmountToPrint';
    return null;
  }

  async function download(kind: 'pdf' | 'xlsx') {
    reset();
    const stop = missing(kind);
    if (stop) return setProblem({ text: stop });
    const body = handoverBody({
      runId: run.id,
      choice,
      unit,
      chosen: onSheet.map((row) => row.employee.id),
      pdf: kind === 'pdf' ? { language, perEmployee } : null,
    });
    setBusy(kind);
    const outcome = await callApi<unknown>(() => (kind === 'pdf' ? reportsApi.handoverPdf(client, body) : reportsApi.handoverXlsx(client, body)));
    setBusy(null);
    if (outcome.ok) {
      saveBlob(`salary-handover-${run.month}.${kind}`, outcome.data as Blob);
      return setDone(true);
    }
    const { details } = outcome.failure;
    // The run went back for recalculation meanwhile: the page shows its real status instead.
    if (details.some((detail) => detail.code === 'RUN_NOT_APPROVED')) onRunChanged();
    const refusal = handoverRefusal(details);
    setProblem(refusal ? { text: refusal } : { failure: outcome.failure });
  }

  return (
    <div className="flex flex-col gap-4">
      {run.status === 'APPROVED' ? (
        <InlineMessage tone="warning" role="status">
          {t('hs.review')}{' '}
          <Link href={PAYROLL_PATHS.run(run.id)} className="font-medium underline underline-offset-4">
            {t('open.run')}
          </Link>
        </InlineMessage>
      ) : null}

      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-semibold">{t('hs.who')}</legend>
        <div className="flex flex-wrap gap-x-6">
          {CHOICES.map((key) => (
            <label key={key} className="flex min-h-(--control-height) items-center gap-2 text-sm font-medium max-sm:min-h-11 max-sm:w-full">
              <input type="radio" name="handover-choice" className="size-4 accent-primary" checked={choice === key} onChange={() => choose(key)} />
              {t(`hs.${key}`)}
            </label>
          ))}
        </div>
      </fieldset>
      {choice === 'dept' ? (
        <div ref={unitRef}>
          <Field label={t('hs.department')} required className="max-w-sm">
            {(control) => (
              <Select
                {...control}
                value={unit ?? ''}
                onChange={(event) => {
                  reset();
                  navigate(PAYROLL_PATHS.handover(run.id, event.target.value || undefined), { replace: true });
                }}
              >
                <option value="">{t('hs.pickDepartment')}</option>
                {units.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
      ) : null}

      <div>
        <CheckboxField
          name="per-employee"
          label={t('hs.perEmployee')}
          checked={perEmployee}
          onChange={(on) => {
            reset();
            setPerEmployee(on);
          }}
        />
        <p className="text-xs text-muted-foreground">
          {perEmployee ? t('hs.perEmployeeHint') : t('hs.privacy')}
          {perEmployee && totals.withoutAmount > 0 ? <> {t('hs.perEmployeeLeftOut', { n: totals.withoutAmount })}</> : null}
        </p>
      </div>

      {report.state.status === 'ready' && choice === 'all' && rows.length < run.employee_count ? (
        <InlineMessage tone="warning" role="status">
          {t('hs.part', { n: rows.length, total: run.employee_count })}
        </InlineMessage>
      ) : null}

      {report.state.status === 'failed' ? null : (
        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-3">
            <p role="status" className="text-sm">
              {report.state.status === 'ready' && !waitingForUnit ? (
                <>
                  {t('hs.count', { count: totals.count })} · {t('hs.due')}{' '}
                  <span className="text-base font-semibold">
                    <Sar halalas={totals.due} unit />
                  </span>
                </>
              ) : null}
            </p>
            <div className="flex flex-wrap gap-2 max-sm:w-full">
              <Button type="button" className="max-sm:h-11 max-sm:w-full" disabled={!!busy || report.state.status === 'loading'} aria-busy={busy === 'pdf' || undefined} onClick={() => void download('pdf')}>
                <DownloadIcon aria-hidden="true" />
                {busy === 'pdf' ? t('hs.preparing') : t('hs.pdf')}
              </Button>
              <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" disabled={!!busy || report.state.status === 'loading'} aria-busy={busy === 'xlsx' || undefined} onClick={() => void download('xlsx')}>
                <FileSpreadsheetIcon aria-hidden="true" />
                {busy === 'xlsx' ? t('hs.preparing') : t('hs.xlsx')}
              </Button>
            </div>
          </div>
          <div role="status" aria-live="polite" className="text-sm text-muted-foreground">
            {busy ? t('hs.preparing') : done ? t('hs.ready') : null}
          </div>
          {problem && 'text' in problem ? (
            <InlineMessage tone="danger" role="alert">
              {t(problem.text)}
            </InlineMessage>
          ) : problem ? (
            <SaveFailureMessage failure={problem.failure} />
          ) : null}
        </div>
      )}

      {waitingForUnit ? null : report.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : report.state.status === 'failed' ? (
        <ApiFailureState failure={report.state.failure} onRetry={report.reload} />
      ) : rows.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t(choice === 'dept' ? 'hs.emptyDept' : 'hs.empty')} />
      ) : (
        <div ref={listRef} tabIndex={-1} role="group" aria-label={t('hs.list')} className="flex flex-col gap-3 outline-none focus-visible:ring-2 focus-visible:ring-ring">
          {choice === 'some' ? (
            <div className="flex flex-wrap items-end gap-4">
              <Field label={t('table.search')} className="w-full max-w-sm">
                {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
              </Field>
              <CheckboxField
                name="select-shown"
                label={t('hs.selectShown')}
                checked={shown.length > 0 && shown.every((row) => chosen.has(row.employee.id))}
                onChange={(on) => toggle(shown.map((row) => row.employee.id), on)}
              />
              <p role="status" className="flex min-h-(--control-height) items-center text-sm">
                {t('hs.chosen', { n: onSheet.length })}
              </p>
            </div>
          ) : null}
          {shown.length === 0 ? (
            <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} />
          ) : (
            <People runId={run.id} rows={shown} totals={totals} chosen={choice === 'some' ? chosen : null} onToggle={(id, on) => toggle([id], on)} />
          )}
        </div>
      )}
      <p className="text-xs text-muted-foreground">{t('hs.foot')}</p>
    </div>
  );
}

/** A table from 640 px up, cards on a phone. `chosen` null = everybody listed is on the sheet. */
function People({
  runId,
  rows,
  totals,
  chosen,
  onToggle,
}: {
  runId: string;
  rows: readonly HandoverRow[];
  totals: HandoverTotals;
  chosen: ReadonlySet<string> | null;
  onToggle: (id: string, on: boolean) => void;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const caption = t('hs.list');
  const nameOf = ({ employee }: HandoverRow) => pick(employee.full_name_ar, employee.full_name_en);
  const unitOf = ({ employee }: HandoverRow) => pick(employee.org_unit_name_ar ?? '', employee.org_unit_name_en ?? '') || t('hs.noDepartment');
  const nothing = (row: HandoverRow): ReactNode =>
    row.net > 0 ? null : <span className="block text-xs font-normal text-muted-foreground">{t('hs.none')}</span>;
  const checkbox = (row: HandoverRow) => (
    <input
      type="checkbox"
      className="size-5 accent-primary"
      aria-label={t('hs.choose', { name: nameOf(row) })}
      checked={chosen?.has(row.employee.id) ?? false}
      onChange={(event) => onToggle(row.employee.id, event.target.checked)}
    />
  );
  return (
    <>
      <div className="max-sm:hidden">
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                {chosen ? <th scope="col" className={thClasses}><span className="sr-only">{t('hs.some')}</span></th> : null}
                <th scope="col" className={thClasses}>{t('hs.number')}</th>
                <th scope="col" className={thClasses}>{t('hs.name')}</th>
                <th scope="col" className={thClasses}>{t('hs.department')}</th>
                <th scope="col" className={moneyClasses}>{t('hist.gross')}</th>
                <th scope="col" className={moneyClasses}>{t('col.deductions')}</th>
                <th scope="col" className={moneyClasses}>{t('col.net')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.employee.id} className="border-t border-border">
                  {chosen ? <td className={tdClasses}>{checkbox(row)}</td> : null}
                  <td className={tdClasses}><bdi dir="ltr" className="font-mono">{row.employee.employee_code}</bdi></td>
                  <th scope="row" className={thClasses}>
                    <Link href={PAYROLL_PATHS.payslip(runId, row.employee.id)} className={linkClasses}>
                      {nameOf(row)}
                    </Link>
                  </th>
                  <td className={tdClasses}>{unitOf(row)}</td>
                  <td className={moneyClasses}><Sar halalas={row.gross} /></td>
                  <td className={moneyClasses}><Sar halalas={row.deductions} /></td>
                  <td className={`${moneyClasses} font-semibold`}>
                    <Sar halalas={row.net} />
                    {nothing(row)}
                  </td>
                </tr>
              ))}
            </tbody>
            <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                <th scope="row" colSpan={chosen ? 4 : 3} className={thClasses}>
                  {t('hs.total')} · {t('hs.count', { count: totals.count })}
                </th>
                <td className={moneyClasses}><Sar halalas={totals.gross} /></td>
                <td className={moneyClasses}><Sar halalas={totals.deductions} /></td>
                <td className={moneyClasses}><Sar halalas={totals.net} /></td>
              </tr>
            </tfoot>
          </table>
        </TableRegion>
      </div>
      <ul aria-label={caption} className="flex flex-col gap-3 sm:hidden">
        {rows.map((row) => (
          <li key={row.employee.id} className="flex items-start gap-3 rounded-card border border-border bg-card p-4 text-sm">
            {chosen ? <span className="flex size-11 shrink-0 items-center justify-center">{checkbox(row)}</span> : null}
            <div className="min-w-0 flex-1">
              <p className="flex flex-wrap items-baseline justify-between gap-2">
                <Link href={PAYROLL_PATHS.payslip(runId, row.employee.id)} className={`${linkClasses} min-w-0 break-words font-medium`}>
                  {nameOf(row)}
                </Link>
                <span className="text-base font-semibold">
                  <span className="sr-only">{t('col.net')} </span>
                  <Sar halalas={row.net} unit />
                  {nothing(row)}
                </span>
              </p>
              <p className="text-xs text-muted-foreground">
                <bdi dir="ltr" className="font-mono">{row.employee.employee_code}</bdi> · {unitOf(row)}
              </p>
              <p className="mt-1 flex flex-wrap gap-x-4 text-xs text-muted-foreground">
                <span>{t('hist.gross')} <Sar halalas={row.gross} /></span>
                <span>{t('col.deductions')} <Sar halalas={row.deductions} /></span>
              </p>
            </div>
          </li>
        ))}
      </ul>
    </>
  );
}
