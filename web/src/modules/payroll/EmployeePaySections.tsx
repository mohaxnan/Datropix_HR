import type { ApiClient } from '@datropix/api-client';
import { CalculatorIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type DependencyList, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { EmployeeEntryDialog, type PayEmployee } from './EmployeeEntryDialog';
import { DeleteEntryDialog } from './EntryDialog';
import { EntryFilesButton, EntryFilesDialog } from './EntryFiles';
import { isOpenRun } from './entryMonth';
import { PAYROLL_PATHS } from './paths';
import { PaidLine } from './payments/paymentsUi';
import { PAYROLL_MAX_PAGE, payrollApi } from './payrollApi';
import { warningKey } from './payrollModel';
import type { EntryKind, PayHistory, PayHistoryMonth, PayrollRun, RunEntry } from './payrollTypes';
import { EntryValue, RecalculateNotice, RunStatusBadge, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities, useLineLabel } from './payrollUi';
import { isOutside } from './EntryWayField';
import { OutsideMark } from './OutsideRun';
import { usePayrollTranslation } from './usePayrollTranslation';
import { TrialBadge } from './trial/TrialUi';

const linkClasses = 'text-primary underline-offset-4 hover:underline';

/**
 * `useApiLoad` that also reads again without a loading flash when `version` goes up (after a save the
 * button that opened the dialog must stay, so focus can return to it). If that read fails, the old
 * numbers are not kept: the normal load runs and shows its error.
 */
function useQuietLoad<T>(load: () => Promise<ClientResult<T>>, deps: DependencyList, version: number) {
  const loaded = useApiLoad(load, deps);
  const { setData, reload } = loaded;
  const loadRef = useRef(load);
  const seen = useRef(version);
  useEffect(() => {
    loadRef.current = load;
  });
  useEffect(() => {
    if (seen.current === version) return;
    seen.current = version;
    let active = true;
    void callApi(() => loadRef.current()).then((outcome) => {
      if (!active) return;
      if (outcome.ok) setData(outcome.data);
      else reload();
    });
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `deps` drop an answer that is out of date
  }, [version, setData, reload, ...deps]);
  return loaded;
}

interface CurrentMonth {
  run: PayrollRun;
  /** His line in that run; null when he has neither a payslip nor an entry there. */
  month: PayHistoryMonth | null;
}

/** The runs of his legal entity that are not locked yet (newest first), each with his own numbers. */
async function loadCurrentMonths(client: ApiClient, employee: PayEmployee): Promise<ClientResult<CurrentMonth[]>> {
  const runs = await payrollApi.listRuns(client, { legal_entity_id: employee.legal_entity_id, limit: PAYROLL_MAX_PAGE });
  if (!runs.data) return { error: runs.error, response: runs.response };
  const current = runs.data.items.filter((run) => run.status !== 'LOCKED');
  const years = [...new Set(current.map((run) => Number(run.month.slice(0, 4))))];
  const months: PayHistoryMonth[] = [];
  for (const history of await Promise.all(years.map((year) => payrollApi.payHistory(client, employee.id, year)))) {
    if (!history.data) return { error: history.error, response: history.response };
    months.push(...history.data.months);
  }
  return {
    data: current.map((run) => ({ run, month: months.find((month) => month.run_id === run.id) ?? null })),
    response: runs.response,
  };
}

/**
 * The payroll part of the employee's file (spec 14 §2 and §4): the current month with "add deduction",
 * the items entered by hand, and the previous salaries. Each part loads on its own.
 */
export function EmployeePaySections({ employee, noContract, changes = 0 }: { employee: PayEmployee; noContract: boolean; /** Goes up when his salary was changed beside it. */ changes?: number }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  // Adding, deleting and the files of an entry: the amounts right (T-0244 S3); recalculating stays with mayManage.
  const mayEdit = permissions.can(PERMISSION.payrollRunEditAmounts);
  const thisYear = Number(useTodayCivilDate().slice(0, 4));
  const [own, setVersion] = useState(0);
  const version = own + changes;
  /** null = the server's choice: the newest year with data. */
  const [year, setYear] = useState<number | null>(null);
  const [adding, setAdding] = useState<EntryKind | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const current = useQuietLoad(() => loadCurrentMonths(client, employee), [client, employee.id, employee.legal_entity_id], version);
  const history = useQuietLoad(() => payrollApi.payHistory(client, employee.id, year ?? undefined), [client, employee.id, year], version);
  const data = history.state.status === 'ready' ? history.state.data : null;
  // The picker stays while another year loads.
  const [years, setYears] = useState<number[]>([]);
  useEffect(() => {
    if (data) setYears([...new Set([...data.years, data.year])].sort((a, b) => b - a));
  }, [data]);
  const shownYear = data?.year ?? year ?? thisYear;
  const refresh = () => setVersion((n) => n + 1);

  function saved(entry: RunEntry, run: PayrollRun) {
    setAdding(null);
    setNotice(t(isOutside(entry) ? 'saved.outside' : run.status === 'DRAFT' ? 'saved.draft' : 'saved.calculated'));
    // Show the year the item landed in, so the new row is in the list.
    const landed = Number(run.month.slice(0, 4));
    if (landed !== shownYear) setYear(landed);
    refresh();
  }

  return (
    <>
      <section aria-labelledby="pay-current" className="flex flex-col gap-3">
        <h2 id="pay-current" className="text-base font-semibold">
          {t('open.noOpenTitle')}
        </h2>
        <Notice text={notice} />
        {noContract ? <InlineMessage tone="warning">{t('open.noContract')}</InlineMessage> : null}
        {current.state.status === 'loading' ? <LoadingState lines={3} /> : null}
        {current.state.status === 'failed' ? (
          <ApiFailureState failure={current.state.failure} onRetry={current.reload} headingLevel={3} />
        ) : null}
        {current.state.status === 'ready' && !current.state.data.some(({ run }) => isOpenRun(run)) ? (
          <p className="text-sm text-muted-foreground">{t('open.noOpen')}</p>
        ) : null}
        {current.state.status === 'ready'
          ? current.state.data.map((item) => (
              <CurrentMonthCard
                key={item.run.id}
                item={item}
                employeeId={employee.id}
                mayManage={mayManage}
                noContract={noContract}
                onRecalculated={() => {
                  setNotice(t('run.done.calculated'));
                  refresh();
                }}
                onStale={refresh}
              />
            ))
          : null}
        {mayEdit ? (
          <div className="flex flex-wrap gap-2">
            <Button type="button" className="max-sm:h-11 max-sm:w-full" onClick={() => setAdding('DEDUCTION')}>
              <PlusIcon aria-hidden="true" />
              {t('add.deduction')}
            </Button>
            <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" onClick={() => setAdding('ADDITION')}>
              <PlusIcon aria-hidden="true" />
              {t('add.addition')}
            </Button>
          </div>
        ) : current.state.status === 'ready' && current.state.data.some(({ run }) => isOpenRun(run)) ? (
          <p className="text-sm text-muted-foreground">{t('amountsRight.noRight')}</p>
        ) : null}
      </section>

      {years.length > 0 ? (
        <label className="flex items-center gap-2 text-sm font-medium">
          {t('hist.year')}
          <Select className="w-28" value={shownYear} onChange={(event) => setYear(Number(event.target.value))}>
            {(years.includes(shownYear) ? years : [shownYear, ...years]).map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </Select>
        </label>
      ) : null}

      {history.state.status === 'loading' ? <LoadingState lines={5} /> : null}
      {history.state.status === 'failed' ? (
        <ApiFailureState failure={history.state.failure} onRetry={history.reload} headingLevel={3} />
      ) : null}
      {data ? (
        <>
          <EnteredItems
            history={data}
            mayEdit={mayEdit}
            onDeleted={() => {
              setNotice(t('saved.deleted'));
              refresh();
            }}
            onStale={refresh}
          />
          <PreviousSalaries history={data} employeeId={employee.id} />
        </>
      ) : null}

      {adding ? (
        <EmployeeEntryDialog
          employee={employee}
          initialKind={adding}
          onClose={(unsure) => {
            setAdding(null);
            if (unsure) refresh();
          }}
          onSaved={saved}
        />
      ) : null}
    </>
  );
}

function CurrentMonthCard({
  item: { run, month },
  employeeId,
  mayManage,
  noContract,
  onRecalculated,
  onStale,
}: {
  item: CurrentMonth;
  employeeId: string;
  mayManage: boolean;
  noContract: boolean;
  onRecalculated: () => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const label = monthLabel(run.month);
  const payslip = month?.payslip ?? null;
  return (
    <article aria-label={t('open.title', { month: label })} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-sm font-semibold">{t('open.title', { month: label })}</h3>
        <RunStatusBadge status={run.status} />
        <TrialBadge run={run} />
      </div>
      {run.is_trial ? <p className="text-sm text-muted-foreground">{t('trial.employeeCard')}</p> : null}
      {payslip ? (
        <>
          <p className="text-sm">
            {t(run.needs_recalculation ? 'open.netStale' : 'open.net')}{' '}
            <span className="text-lg font-semibold">
              <Sar halalas={payslip.net_amount} unit />
            </span>
          </p>
          <p className="text-sm text-muted-foreground">{t('open.notLocked')}</p>
        </>
      ) : run.status === 'DRAFT' ? (
        <p className="text-sm text-muted-foreground">{t('table.notCalculatedTitle')}</p>
      ) : noContract ? null : (
        <p className="text-sm text-muted-foreground">{t('err.notInRun', { month: label })}</p>
      )}
      {payslip?.warnings.includes('MANUAL_DEDUCTIONS_OVER_HALF_WAGE') ? (
        <InlineMessage tone="warning">{t(warningKey('MANUAL_DEDUCTIONS_OVER_HALF_WAGE', isOpenRun(run)))}</InlineMessage>
      ) : null}
      {run.needs_recalculation ? (
        <RecalculateNotice run={run} mayManage={mayManage} onRecalculated={onRecalculated} onStale={onStale} />
      ) : null}
      <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
        {payslip ? (
          <Link href={PAYROLL_PATHS.payslip(run.id, employeeId)} className={linkClasses}>
            {t('open.payslip')} <span className="sr-only">{label}</span>
          </Link>
        ) : null}
        <Link href={PAYROLL_PATHS.run(run.id)} className={linkClasses}>
          {t('open.run')} <span className="sr-only">{label}</span>
        </Link>
        {run.status === 'REVIEWED' && run.approval_request_id ? (
          <Link href={`/requests/${run.approval_request_id}`} className={linkClasses}>
            {t('run.openRequest')}
          </Link>
        ) : null}
      </p>
    </article>
  );
}

/** The legal entity under a month, only when the year has more than one (he moved). */
function useEntityOfMonth(history: PayHistory) {
  const entities = useLegalEntities();
  const several = new Set(history.months.map((month) => month.legal_entity_id)).size > 1;
  return (month: PayHistoryMonth) => (several ? entities.name(month.legal_entity_id) : null);
}

function EnteredItems({
  history,
  mayEdit,
  onDeleted,
  onStale,
}: {
  history: PayHistory;
  mayEdit: boolean;
  onDeleted: () => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const entityOf = useEntityOfMonth(history);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [removing, setRemoving] = useState<{ entry: RunEntry; month: string } | null>(null);
  const [filesOf, setFilesOf] = useState<{ entry: RunEntry; readOnly: boolean } | null>(null);
  const months = history.months.filter((month) => month.entries.length > 0);
  return (
    <section aria-labelledby="pay-entries" className="flex flex-col gap-3">
      <h2 id="pay-entries" ref={headingRef} tabIndex={-1} className="text-base font-semibold outline-none">
        {t('list.title')}
      </h2>
      {months.length === 0 ? (
        <p className="rounded-card border border-border p-4 text-sm text-muted-foreground">{t('list.empty', { year: history.year })}</p>
      ) : (
        months.map((month) => (
          <div key={month.run_id}>
            <h3 className="mb-1 flex flex-wrap items-center gap-2 text-sm font-medium">
              {monthLabel(month.month)} <RunStatusBadge status={month.status} />
              {entityOf(month) ? <span className="text-xs font-normal text-muted-foreground">{entityOf(month)}</span> : null}
            </h3>
            <ul
              aria-label={`${t('list.title')} · ${monthLabel(month.month)}`}
              className="divide-y divide-border rounded-card border border-border bg-card"
            >
              {month.entries.map((entry) => (
                <li key={entry.id} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2 text-sm">
                  <span className="min-w-0 flex-1 break-words">
                    <span className="text-muted-foreground">{t(`kind.${entry.kind}`)}</span>{' '}
                    {entry.kind === 'OVERTIME' ? null : <span className="font-medium">{lineLabel(entry)}</span>} <OutsideMark entry={entry} />
                    {entry.note ? <span className="block text-xs text-muted-foreground">{t('list.note', { note: entry.note })}</span> : null}
                  </span>
                  <span className="font-medium">
                    <EntryValue entry={entry} signed />
                  </span>
                  <EntryFilesButton
                    entry={entry}
                    editable={mayEdit && isOpenRun(month)}
                    of={lineLabel(entry)}
                    onOpen={() => setFilesOf({ entry, readOnly: !(mayEdit && isOpenRun(month)) })}
                  />
                  {mayEdit && isOpenRun(month) ? (
                    <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => setRemoving({ entry, month: month.month })}>
                      <Trash2Icon aria-hidden="true" />
                      {t('entries.remove')} <span className="sr-only">{lineLabel(entry)}</span>
                    </Button>
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        ))
      )}
      <p className="text-xs text-muted-foreground">{t('list.auto')}</p>
      {filesOf ? (
        <EntryFilesDialog
          entry={filesOf.entry}
          readOnly={filesOf.readOnly}
          onClose={() => {
            setFilesOf(null);
            onStale();
          }}
        />
      ) : null}
      {removing ? (
        <DeleteEntryDialog
          entry={removing.entry}
          month={removing.month}
          onClose={() => setRemoving(null)}
          onRefused={onStale}
          onDeleted={() => {
            setRemoving(null);
            onDeleted();
            // The row's button is gone: focus stays in this section.
            requestAnimationFrame(() => headingRef.current?.focus());
          }}
        />
      ) : null}
    </section>
  );
}

function PreviousSalaries({ history, employeeId }: { history: PayHistory; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const entityOf = useEntityOfMonth(history);
  const rows = history.months.flatMap((month) => (month.status === 'LOCKED' && month.payslip ? [{ month, payslip: month.payslip }] : []));
  const totals = history.locked_totals;
  const title = t('hist.title');
  const totalLabel = t('hist.total', { year: history.year });
  return (
    <section aria-labelledby="pay-history" className="flex flex-col gap-3">
      <h2 id="pay-history" className="text-base font-semibold">
        {title}
      </h2>
      {rows.length === 0 ? (
        <EmptyState
          icon={CalculatorIcon}
          title={history.years.length > 0 ? t('hist.emptyYear', { year: history.year }) : t('hist.empty')}
          headingLevel={3}
        />
      ) : (
        <>
          <div className="max-sm:hidden">
            <TableRegion label={title}>
              <table className="w-full text-sm">
                <caption className="sr-only">{title}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('col.month')}</th>
                    <th scope="col" className={moneyClasses}>{t('hist.gross')}</th>
                    <th scope="col" className={moneyClasses}>{t('col.deductions')}</th>
                    <th scope="col" className={moneyClasses}>{t('col.net')}</th>
                    <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map(({ month, payslip }) => (
                    <tr key={month.run_id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        {monthLabel(month.month)}
                        {entityOf(month) ? <span className="block text-xs font-normal text-muted-foreground">{entityOf(month)}</span> : null}
                        <PaidLine payment={month.payment} />
                      </th>
                      <td className={moneyClasses}><Sar halalas={payslip.gross_amount} /></td>
                      <td className={moneyClasses}><Sar halalas={payslip.deduction_amount} /></td>
                      <td className={`${moneyClasses} font-semibold`}><Sar halalas={payslip.net_amount} /></td>
                      <td className={tdClasses}>
                        <Link href={PAYROLL_PATHS.payslip(month.run_id, employeeId)} className={linkClasses}>
                          {t('open.payslip')} <span className="sr-only">{monthLabel(month.month)}</span>
                        </Link>
                      </td>
                    </tr>
                  ))}
                </tbody>
                <tfoot className="border-t-2 border-border font-semibold">
                  <tr>
                    <th scope="row" className={thClasses}>{totalLabel}</th>
                    <td className={moneyClasses}><Sar halalas={totals.gross_amount} /></td>
                    <td className={moneyClasses}><Sar halalas={totals.deduction_amount} /></td>
                    <td className={moneyClasses}><Sar halalas={totals.net_amount} /></td>
                    <td className={tdClasses}>{t('hist.months', { count: totals.months })}</td>
                  </tr>
                </tfoot>
              </table>
            </TableRegion>
          </div>
          <ul aria-label={title} className="flex flex-col gap-3 sm:hidden">
            {rows.map(({ month, payslip }) => (
              <li key={month.run_id}>
                <Link
                  href={PAYROLL_PATHS.payslip(month.run_id, employeeId)}
                  className="block rounded-card border border-border bg-card p-4 outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <SalaryCard label={monthLabel(month.month)} note={entityOf(month)} amounts={payslip} />
                  <PaidLine payment={month.payment} />
                </Link>
              </li>
            ))}
            <li className="rounded-card border border-border bg-muted p-4">
              <SalaryCard label={totalLabel} note={t('hist.months', { count: totals.months })} amounts={totals} />
            </li>
          </ul>
        </>
      )}
      <p className="text-xs text-muted-foreground">{t('hist.note')}</p>
    </section>
  );
}

function SalaryCard({
  label,
  note,
  amounts,
}: {
  label: string;
  note: string | null;
  amounts: { gross_amount: number; deduction_amount: number; net_amount: number };
}) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <p className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="text-sm font-medium">{label}</span>
        <span className="text-lg font-semibold">
          <span className="sr-only">{t('col.net')} </span>
          <Sar halalas={amounts.net_amount} unit />
        </span>
      </p>
      {note ? <p className="text-xs text-muted-foreground">{note}</p> : null}
      <p className="mt-1 flex flex-wrap gap-x-4 text-xs text-muted-foreground">
        <span>{t('hist.gross')} <Sar halalas={amounts.gross_amount} /></span>
        <span>{t('col.deductions')} <Sar halalas={amounts.deduction_amount} /></span>
      </p>
    </>
  );
}
