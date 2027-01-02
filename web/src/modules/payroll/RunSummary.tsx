import type { ApiClient, Schemas } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import type { PayrollRun } from './payrollTypes';
import { inPayOrder } from './run/runPageModel';

// The run summary (T-0244 S1): what an approver reads at a glance. Every figure is the server's
// (`GET /v1/payroll/runs/{run_id}/summary`): nothing is added up or merged here. A reader with fewer rights may get
// fewer, broader items (small ones merged by the server): they are shown as they come. `run/RunReport` shows it.

export type RunSummaryData = Schemas['RunSummary'];
export type SummaryItem = Schemas['RunColumn'];
type Totals = Schemas['RunGroupTotals'];

/** The groups in the order they stand; `EARNING` only holds an earning the server sent without a group. */
export const SUMMARY_GROUPS = ['FIXED_PAY', 'ADDITION', 'EARNING', 'DEDUCTION', 'EMPLOYER'] as const;
export type SummaryGroup = (typeof SUMMARY_GROUPS)[number];

/** Where an item stands: the server's group; without one (an older server) its kind, never a guess at salary. */
export function summaryGroupOf(item: Pick<SummaryItem, 'group' | 'kind'>): SummaryGroup {
  if (item.group && item.group !== 'PAYMENT') return item.group;
  return item.kind === 'DEDUCTION' ? 'DEDUCTION' : item.kind === 'EMPLOYER' ? 'EMPLOYER' : 'EARNING';
}

/** The items under their groups, the salary items in the order of the table (`inPayOrder`), the others as the server sent them; empty groups are left out. */
export function itemsByGroup(items: readonly SummaryItem[]): Array<{ group: SummaryGroup; items: SummaryItem[] }> {
  const ordered = inPayOrder(items);
  return SUMMARY_GROUPS.map((group) => ({ group, items: ordered.filter((item) => summaryGroupOf(item) === group) })).filter(
    (entry) => entry.items.length > 0,
  );
}

/** The group's total as the server sent it; `EARNING` has none of its own. */
export function groupTotalOf(totals: Totals, group: SummaryGroup): number | null {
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

/** What the report shows instead of the summary; `hidden` = the reader may not see it (403): nothing at all. */
export type SummaryProblem = 'hidden' | 'notFound' | 'notCalculated' | 'failed';

export function summaryProblemOf(failure: ApiFailure): SummaryProblem {
  if (failure.kind === 'denied') return 'hidden';
  if (failure.code === 'NOT_FOUND') return 'notFound';
  if (failure.details.some((detail) => detail.code === 'NOT_CALCULATED')) return 'notCalculated';
  return 'failed';
}

/** Whom the figures are of (T-0280 S5): values with a comma between them, as the server takes them. */
export type SummaryQuery = Partial<Record<'department_id' | 'location_id' | 'job_title_id' | 'nationality' | 'payment' | 'employment_kind', string>>;

const loadSummary = (client: ApiClient, runId: string, query: SummaryQuery) =>
  client.GET('/v1/payroll/runs/{run_id}/summary', { params: { path: { run_id: runId }, query } });

/**
 * The summary of a calculated run, read again with every calculation: the page takes the last run's figures from it, and
 * the report shows the rest. A reader without the right (403, `hidden`) never sees even the button that opens it.
 * With a `query` every figure is of the people it finds.
 */
export function useRunSummary(run: Pick<PayrollRun, 'id' | 'calculated_at'>, query: SummaryQuery = {}) {
  const client = useApiClient();
  const { id, calculated_at: calculatedAt } = run;
  const asked = JSON.stringify(query);
  const { state, reload } = useApiLoad<RunSummaryData | null>(
    () => (calculatedAt ? loadSummary(client, id, JSON.parse(asked) as SummaryQuery) : Promise.resolve({ data: null, response: new Response() })),
    [client, id, calculatedAt, asked],
  );
  return { state, reload, problem: state.status === 'failed' ? summaryProblemOf(state.failure) : null };
}

export type LoadedRunSummary = ReturnType<typeof useRunSummary>;
