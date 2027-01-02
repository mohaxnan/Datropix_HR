import type { LoadedExclusions } from '../holds/RunExclusions';
import type { PayrollRun } from '../payrollTypes';
import type { LoadedRunSummary } from '../RunSummary';

/** Whom the run pays and how much, for the question before sending (q1084-1). The totals of the run also hold the people it leaves out. */
export type PaidFigures =
  | { state: 'checking' }
  | { state: 'failed' }
  /** This reader is not told who is left out: the figures are those of the whole run. */
  | { state: 'whole'; people: number; net: number }
  /** `net` null = the server does not show it to this reader. */
  | { state: 'known'; people: number; net: number | null; leftOut: number };

const sameTime = (a: string, b: string) => Date.parse(a) === Date.parse(b);

/** Only ever of the calculation the run has now: `summary` is the answer itself, never one kept from before. */
export function paidFiguresOf(
  run: Pick<PayrollRun, 'calculated_at' | 'employee_count' | 'net_total'>,
  summary: Pick<LoadedRunSummary, 'state' | 'problem'>,
  exclusions: Pick<LoadedExclusions, 'state' | 'total' | 'failed'>,
): PaidFigures {
  const { state } = summary;
  if (state.status === 'loading') return { state: 'checking' };
  if (state.status === 'ready' && state.data) {
    const { calculated_at: at, counts, in_run: paid, totals } = state.data;
    // Somebody calculated again since the page was read: figures of two calculations are not put side by side.
    if (at && run.calculated_at && !sameTime(at, run.calculated_at)) return { state: 'failed' };
    return { state: 'known', people: counts.included - counts.left_out, net: paid?.net ?? (counts.left_out === 0 ? totals.net : null), leftOut: counts.left_out };
  }
  if (summary.problem !== 'hidden') return { state: 'failed' };
  // No summary for this reader: the list of the left-out people still says how many they are.
  if (exclusions.state.status === 'loading') return { state: 'checking' };
  if (exclusions.failed) return { state: 'failed' };
  const { total } = exclusions;
  if (total === null) return { state: 'whole', people: run.employee_count, net: run.net_total };
  return { state: 'known', people: run.employee_count - total, net: total === 0 ? run.net_total : null, leftOut: total };
}
