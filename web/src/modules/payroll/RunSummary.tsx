import type { ApiClient, Schemas } from '@datropix/api-client';
import { ArrowDownIcon, ArrowUpIcon, MinusIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { Sar, moneyClasses, tdClasses, thClasses } from './payrollUi';
import type { PayrollRun } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

// The run summary (T-0244 S1): what an approver reads at a glance. Every figure is the server's
// (`GET /v1/payroll/runs/{run_id}/summary`): nothing is added up or merged here. A reader with fewer rights may get
// fewer, broader items (small ones merged by the server): they are shown as they come.

export type RunSummaryData = Schemas['RunSummary'];
type Item = Schemas['RunColumn'];
type Totals = Schemas['RunGroupTotals'];

/** The groups in the order they stand; `EARNING` only holds an earning the server sent without a group. */
export const SUMMARY_GROUPS = ['FIXED_PAY', 'ADDITION', 'EARNING', 'DEDUCTION', 'EMPLOYER'] as const;
export type SummaryGroup = (typeof SUMMARY_GROUPS)[number];

/** Where an item stands: the server's group; without one (an older server) its kind, never a guess at salary. */
export function summaryGroupOf(item: Pick<Item, 'group' | 'kind'>): SummaryGroup {
  if (item.group && item.group !== 'PAYMENT') return item.group;
  return item.kind === 'DEDUCTION' ? 'DEDUCTION' : item.kind === 'EMPLOYER' ? 'EMPLOYER' : 'EARNING';
}

/** The items under their groups, in the server's order inside each group; empty groups are left out. */
export function itemsByGroup(items: readonly Item[]): Array<{ group: SummaryGroup; items: Item[] }> {
  return SUMMARY_GROUPS.map((group) => ({ group, items: items.filter((item) => summaryGroupOf(item) === group) })).filter(
    (entry) => entry.items.length > 0,
  );
}

/** The group's total as the server sent it; `EARNING` has none of its own. */
function groupTotalOf(totals: Totals, group: SummaryGroup): number | null {
  switch (group) {
    case 'FIXED_PAY':
      return totals.fixed_pay;
    case 'ADDITION':
      return totals.additions;
    case 'DEDUCTION':
      return totals.deductions;
    case 'EMPLOYER':
      return totals.employer;
    default:
      return null;
  }
}

/** What the panel shows instead of the summary; `hidden` = the reader may not see it (403): nothing at all. */
export type SummaryProblem = 'hidden' | 'notFound' | 'notCalculated' | 'failed';

export function summaryProblemOf(failure: ApiFailure): SummaryProblem {
  if (failure.kind === 'denied') return 'hidden';
  if (failure.code === 'NOT_FOUND') return 'notFound';
  if (failure.details.some((detail) => detail.code === 'NOT_CALCULATED')) return 'notCalculated';
  return 'failed';
}

const loadSummary = (client: ApiClient, runId: string) =>
  client.GET('/v1/payroll/runs/{run_id}/summary', { params: { path: { run_id: runId } } });

/**
 * The run summary as a section that opens on demand. It is read as the run page opens, so a reader without the right
 * never sees even its heading; read again with every calculation (`calculated_at` is in the key of the caller).
 */
export function RunSummary({ run, outdated }: { run: Pick<PayrollRun, 'id'>; /** Changed after the calculation. */ outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const summary = useApiLoad(() => loadSummary(client, run.id), [client, run.id]);
  const [open, setOpen] = useState(false);
  const problem = summary.state.status === 'failed' ? summaryProblemOf(summary.state.failure) : null;
  if (problem === 'hidden') return null;

  let body: ReactNode = null;
  if (summary.state.status === 'loading') body = <LoadingState lines={4} label={t('runSummary.loading')} />;
  else if (problem === 'notFound') body = <InlineMessage tone="warning" role="status">{t('runSummary.notFound')}</InlineMessage>;
  else if (problem === 'notCalculated') body = <InlineMessage tone="info" role="status">{t('runSummary.notCalculated')}</InlineMessage>;
  else if (problem === 'failed') {
    body = (
      <div role="alert" className="flex flex-wrap items-center gap-3">
        <InlineMessage tone="danger">{t('runSummary.failed')}</InlineMessage>
        <Button type="button" variant="outline" size="sm" onClick={summary.reload}>
          {t('runSummary.retry')}
        </Button>
      </div>
    );
  } else if (summary.state.status === 'ready') body = <SummaryBody summary={summary.state.data} outdated={outdated} />;

  return (
    <details
      className="mb-6 rounded-card border border-border bg-card"
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer rounded-card px-4 py-3 font-semibold focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('runSummary.title')}
        <span className="ms-2 text-sm font-normal text-muted-foreground">{t('runSummary.hint')}</span>
      </summary>
      {/* Drawn only while open: its figures repeat the tiles above, and a closed section has nothing to read. */}
      {open ? <div className="flex flex-col gap-6 border-t border-border px-4 py-4">{body}</div> : null}
    </details>
  );
}

function SummaryBody({ summary, outdated }: { summary: RunSummaryData; outdated: boolean }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      {outdated ? (
        <InlineMessage tone="warning" role="status">
          {t('totals.old')}
        </InlineMessage>
      ) : null}
      <div className={cn('flex flex-col gap-6', outdated && 'text-muted-foreground')}>
        <SummaryTotals totals={summary.totals} counts={summary.counts} />
        {/* A reader who is only a party to the run's approval gets totals and counts (the server leaves the rest out). */}
        {summary.breakdown_withheld ? (
          <p className="text-sm text-muted-foreground">{t('runSummary.withheld')}</p>
        ) : (
          <>
            <SummaryItems items={summary.by_item} totals={summary.totals} />
            <SummaryMethods methods={summary.by_payment_method} />
            <SummaryShares
              name="destinations"
              rows={(summary.by_salary_destination ?? []).map((row) => ({ key: row.destination, label: t(`runSummary.destination.${row.destination}`, { defaultValue: row.destination }), people: row.people, net: row.net }))}
            />
            <SummaryShares
              name="kinds"
              rows={(summary.by_employment_kind ?? []).map((row) => ({ key: row.kind, label: t(`runSummary.kind.${row.kind}`, { defaultValue: row.kind }), people: row.people, net: row.net }))}
            />
            <SummaryComparison summary={summary} />
          </>
        )}
      </div>
    </>
  );
}

function SubHeading({ children }: { children: ReactNode }) {
  return <h3 className="mb-2 text-sm font-semibold">{children}</h3>;
}

function SummaryTotals({ totals, counts }: { totals: Totals; counts: RunSummaryData['counts'] }) {
  const { t } = usePayrollTranslation();
  const tiles: Array<{ key: string; label: string; value: ReactNode }> = [
    { key: 'fixed_pay', label: t('totals.salaries'), value: <Sar halalas={totals.fixed_pay} /> },
    { key: 'additions', label: t('totals.additions'), value: <Sar halalas={totals.additions} /> },
    { key: 'gross', label: t('totals.gross'), value: <Sar halalas={totals.gross} /> },
    { key: 'deductions', label: t('totals.deductions'), value: <Sar halalas={totals.deductions} /> },
    { key: 'net', label: t('totals.net'), value: <Sar halalas={totals.net} /> },
    { key: 'employer', label: t('totals.employer'), value: <Sar halalas={totals.employer} /> },
  ];
  const people: Array<{ key: string; label: string; value: number }> = [
    { key: 'included', label: t('runSummary.included'), value: counts.included },
    { key: 'left_out', label: t('runSummary.leftOut'), value: counts.left_out },
  ];
  return (
    <div className="flex flex-col gap-4">
      <section aria-label={t('runSummary.totals')}>
        <SubHeading>{t('runSummary.totals')}</SubHeading>
        <dl className="grid grid-cols-2 gap-3 md:grid-cols-3">
          {tiles.map((tile) => (
            <div key={tile.key} data-summary-total={tile.key} className="rounded-card border border-border p-3">
              <dt className="text-xs text-muted-foreground">{tile.label}</dt>
              <dd className={cn('mt-1 text-lg font-semibold', tile.key === 'net' && 'text-primary')}>{tile.value}</dd>
            </div>
          ))}
        </dl>
      </section>
      <section aria-label={t('runSummary.counts')}>
        <SubHeading>{t('runSummary.counts')}</SubHeading>
        <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
          {people.map((fact) => (
            <div key={fact.key} data-summary-count={fact.key} className="flex gap-2">
              <dt className="text-muted-foreground">{fact.label}</dt>
              <dd className="font-semibold tabular-nums">{fact.value}</dd>
            </div>
          ))}
        </dl>
      </section>
    </div>
  );
}

function SummaryItems({ items, totals }: { items: readonly Item[]; totals: Totals }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const groups = itemsByGroup(items);
  return (
    <section aria-label={t('runSummary.items')}>
      <SubHeading>{t('runSummary.items')}</SubHeading>
      {groups.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('runSummary.noItems')}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <caption className="sr-only">{t('runSummary.itemsCaption')}</caption>
            <thead className="bg-muted/50 text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>
                  {t('runSummary.item')}
                </th>
                <th scope="col" className={cn(thClasses, 'text-end')}>
                  {t('runSummary.people')}
                </th>
                <th scope="col" className={cn(thClasses, 'text-end')}>
                  {t('runSummary.amount')}
                </th>
              </tr>
            </thead>
            {groups.map(({ group, items: inGroup }) => {
              const total = groupTotalOf(totals, group);
              const label = t(`runSummary.group.${group}`);
              return (
                <tbody key={group} data-summary-group={group} className="border-t border-border">
                  <tr>
                    <th scope="colgroup" colSpan={3} className={cn(thClasses, 'bg-muted/30 font-semibold')}>
                      {label}
                    </th>
                  </tr>
                  {inGroup.map((item) => (
                    <tr key={`${item.kind}:${item.code}`} className="border-t border-border">
                      <th scope="row" className={cn(tdClasses, 'font-normal')}>
                        {pick(item.name_ar, item.name_en)}
                      </th>
                      <td className={moneyClasses}>{item.employee_count}</td>
                      <td className={moneyClasses}>
                        <Sar halalas={item.amount} />
                      </td>
                    </tr>
                  ))}
                  {total === null ? null : (
                    <tr className="border-t border-border font-semibold">
                      <th scope="row" className={tdClasses}>
                        {t('runSummary.groupTotal', { group: label })}
                      </th>
                      <td className={moneyClasses} />
                      <td className={moneyClasses}>
                        <Sar halalas={total} />
                      </td>
                    </tr>
                  )}
                </tbody>
              );
            })}
          </table>
        </div>
      )}
    </section>
  );
}

function SummaryMethods({ methods }: { methods: RunSummaryData['by_payment_method'] }) {
  const { t } = usePayrollTranslation();
  return (
    <section aria-label={t('runSummary.methods')}>
      <SubHeading>{t('runSummary.methods')}</SubHeading>
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <caption className="sr-only">{t('runSummary.methodsCaption')}</caption>
          <thead className="bg-muted/50 text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>
                {t('runSummary.method')}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.people')}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.net')}
              </th>
            </tr>
          </thead>
          <tbody>
            {methods.map((row) => (
              <tr key={row.method} data-summary-method={row.method} className="border-t border-border">
                <th scope="row" className={cn(tdClasses, 'font-normal')}>
                  {t(`facts.method.${row.method}`, { defaultValue: row.method })}
                </th>
                <td className={moneyClasses}>{row.people}</td>
                <td className={moneyClasses}>
                  <Sar halalas={row.net} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/**
 * The people and their net by one fact of theirs (T-0244 S8): where the salary goes, or the kind of employment. Every
 * row the server sent, in its order (also with 0 people); nothing when an older server sends none.
 */
function SummaryShares({ name, rows }: { name: 'destinations' | 'kinds'; rows: Array<{ key: string; label: string; people: number; net: number }> }) {
  const { t } = usePayrollTranslation();
  if (rows.length === 0) return null;
  return (
    <section aria-label={t(`runSummary.${name}`)}>
      <SubHeading>{t(`runSummary.${name}`)}</SubHeading>
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <caption className="sr-only">{t(`runSummary.${name}Caption`)}</caption>
          <thead className="bg-muted/50 text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>
                {t(`runSummary.${name}Column`)}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.people')}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.net')}
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key} data-summary-share={row.key} className="border-t border-border">
                <th scope="row" className={cn(tdClasses, 'font-normal')}>
                  {row.label}
                </th>
                <td className={moneyClasses}>{row.people}</td>
                <td className={moneyClasses}>
                  <Sar halalas={row.net} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/** A difference with its direction as an icon and a word (never colour alone); amounts in SAR, people as a count. */
function Change({ value, money }: { value: number; money: boolean }) {
  const { t } = usePayrollTranslation();
  const Icon = value > 0 ? ArrowUpIcon : value < 0 ? ArrowDownIcon : MinusIcon;
  const word = t(value > 0 ? 'runSummary.up' : value < 0 ? 'runSummary.down' : 'runSummary.same');
  return (
    <span className="inline-flex items-center gap-1">
      <Icon className="size-4 shrink-0" aria-hidden="true" />
      <span className="sr-only">{word} </span>
      {money ? (
        <Sar halalas={value} signed />
      ) : (
        <bdi dir="ltr" className="tabular-nums">
          {value > 0 ? `+${value}` : value}
        </bdi>
      )}
    </span>
  );
}

function SummaryComparison({ summary }: { summary: RunSummaryData }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { previous, change } = summary;
  if (!previous || !change) {
    return (
      <section aria-label={t('runSummary.compare')}>
        <SubHeading>{t('runSummary.compare')}</SubHeading>
        <p className="text-sm text-muted-foreground">{t('runSummary.firstRun')}</p>
      </section>
    );
  }
  const month = monthLabel(previous.month);
  const rows: Array<{ key: string; label: string; before: number; now: number; diff: number; money: boolean }> = [
    { key: 'gross', label: t('totals.gross'), before: previous.totals.gross, now: summary.totals.gross, diff: change.gross, money: true },
    {
      key: 'deductions',
      label: t('totals.deductions'),
      before: previous.totals.deductions,
      now: summary.totals.deductions,
      diff: change.deductions,
      money: true,
    },
    { key: 'net', label: t('totals.net'), before: previous.totals.net, now: summary.totals.net, diff: change.net, money: true },
    {
      key: 'included',
      label: t('runSummary.employees'),
      before: previous.included,
      now: summary.counts.included,
      diff: change.included,
      money: false,
    },
  ];
  const people: Array<{ key: string; label: string; value: number }> = [
    { key: 'new', label: t('runSummary.peopleNew'), value: change.people_new },
    { key: 'removed', label: t('runSummary.peopleRemoved'), value: change.people_removed },
    { key: 'changed', label: t('runSummary.peopleChanged'), value: change.people_changed },
  ];
  const figure = (value: number, money: boolean) => (money ? <Sar halalas={value} /> : <span className="tabular-nums">{value}</span>);
  return (
    <section aria-label={t('runSummary.compare')}>
      <SubHeading>{t('runSummary.compare')}</SubHeading>
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <caption className="sr-only">{t('runSummary.compareCaption', { month })}</caption>
          <thead className="bg-muted/50 text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>
                {t('runSummary.figure')}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.previous', { month })}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.current')}
              </th>
              <th scope="col" className={cn(thClasses, 'text-end')}>
                {t('runSummary.difference')}
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.key} data-summary-change={row.key} className="border-t border-border">
                <th scope="row" className={cn(tdClasses, 'font-normal')}>
                  {row.label}
                </th>
                <td className={moneyClasses}>{figure(row.before, row.money)}</td>
                <td className={moneyClasses}>{figure(row.now, row.money)}</td>
                <td className={moneyClasses}>
                  <Change value={row.diff} money={row.money} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <h4 className="mb-1 mt-4 text-sm font-medium">{t('runSummary.peopleTitle', { month })}</h4>
      <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
        {people.map((fact) => (
          <div key={fact.key} data-summary-people={fact.key} className="flex gap-2">
            <dt className="text-muted-foreground">{fact.label}</dt>
            <dd className="font-semibold tabular-nums">{fact.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
