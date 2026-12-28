import { isTrial } from '../trial/trialModel';
import type { PayrollRun, RunAttendance, RunColumns, RunGroupTotals } from '../payrollTypes';

// What the run page shows around its table (T-0278 S2): stages, the attendance chip, tabs, pages and the breakdown of a
// figure. Every amount is the server's; the only number made here is a percentage of two of them.

// --- stages ----------------------------------------------------------------------------------------

export type Stage = 'calculate' | 'review' | 'pay';
export type StageState = 'done' | 'current' | 'todo';

type StageRun = Pick<PayrollRun, 'status' | 'payment' | 'is_trial' | 'nobody_to_pay'>;

/**
 * Where the run stands. A trial run is only calculated; a run that pays nobody, or was locked before payments were
 * recorded here, has no pay stage: nothing is claimed about it.
 */
export function stagesOf(run: StageRun): ReadonlyArray<{ stage: Stage; state: StageState }> {
  if (isTrial(run)) return [{ stage: 'calculate', state: 'current' }];
  const locked = run.status === 'LOCKED';
  const noPay = run.nobody_to_pay === true || (locked && (!run.payment || run.payment.state === 'NOT_TRACKED'));
  const at = locked ? (run.payment?.state === 'DONE' ? 3 : 2) : run.status === 'REVIEWED' || run.status === 'APPROVED' ? 1 : 0;
  const stages: Stage[] = noPay ? ['calculate', 'review'] : ['calculate', 'review', 'pay'];
  return stages.map((stage, index) => ({ stage, state: index < at ? 'done' : index === at ? 'current' : 'todo' }));
}

// --- the attendance sheet --------------------------------------------------------------------------

export type SheetLook = 'OPEN' | 'CONFIRMED' | 'CHANGED' | 'LIVE' | 'NONE';

/** One word for the sheet of the run: a confirmed one looks the same before and after the run used it. */
export const sheetLookOf = (state: RunAttendance['state']): SheetLook => (state === 'READY' || state === 'USED' ? 'CONFIRMED' : state);

// --- the figures -----------------------------------------------------------------------------------

/** The parts of the equation: earnings + additions − deductions = net. */
export type Part = 'earnings' | 'additions' | 'deductions' | 'net';

/**
 * The change from the last run in percent, with its sign and one decimal; null when there is nothing to divide by.
 * The minus is the typographic one, as wide as the plus.
 */
export function percentChange(now: number, before: number | null | undefined): string | null {
  if (!before || before < 0) return null;
  const tenths = Math.round(((now - before) / before) * 1000);
  const text = `${(Math.abs(tenths) / 10).toFixed(1)}%`;
  return tenths === 0 ? text : `${tenths > 0 ? '+' : '\u2212'}${text}`;
}

/** One coloured piece of the bar: a part of the equation, or one item of the run. */
export type Segment = { key: string; amount: number } & ({ part: Exclude<Part, 'net'> } | { item: RunColumns['columns'][number] });

const GROUP_OF = { earnings: 'FIXED_PAY', additions: 'ADDITION', deductions: 'DEDUCTION' } as const;

/** What a part is made of, as the server grouped and added it; an item without an amount is left out. */
export function segmentsOf(part: Part, columns: Pick<RunColumns, 'columns'>, totals: RunGroupTotals): Segment[] {
  if (part === 'net') {
    return [
      { key: 'earnings', part: 'earnings' as const, amount: totals.fixed_pay },
      { key: 'additions', part: 'additions' as const, amount: totals.additions },
      { key: 'deductions', part: 'deductions' as const, amount: totals.deductions },
    ].filter(({ amount }) => amount !== 0);
  }
  return columns.columns
    .filter((item) => item.group === GROUP_OF[part] && item.amount !== 0)
    .map((item) => ({ key: `${item.kind}:${item.code}`, item, amount: item.amount }));
}

/** `/columns` and the run are two answers: true when they are not about the same calculation. */
export const differsFromRun = (totals: RunGroupTotals, run: Pick<PayrollRun, 'net_total' | 'deduction_total' | 'gross_total'>): boolean =>
  totals.net !== run.net_total || totals.deductions !== run.deduction_total || totals.gross !== run.gross_total;

// --- who the table shows ---------------------------------------------------------------------------

export type PeopleTab = 'all' | 'in' | 'out';

export const inTab = (tab: PeopleTab, isLeftOut: boolean): boolean => tab === 'all' || (tab === 'out') === isLeftOut;

// --- pages (the old view) --------------------------------------------------------------------------

export const PAGE_SIZES = [10, 20, 30, 40, 50, 'all'] as const;
export type PageSize = (typeof PAGE_SIZES)[number];
export const DEFAULT_PAGE_SIZE: PageSize = 30;

export const pageCount = (total: number, size: PageSize): number => (size === 'all' ? 1 : Math.max(1, Math.ceil(total / size)));

/** The rows of one page; a page past the end is the last one. Pages count from 1. */
export function pageRows<Row>(rows: readonly Row[], size: PageSize, page: number): readonly Row[] {
  if (size === 'all') return rows;
  const at = Math.min(Math.max(1, page), pageCount(rows.length, size));
  return rows.slice((at - 1) * size, at * size);
}

/** The page a row stands on; 1 when it is not in the list. */
export const pageOfRow = (index: number, size: PageSize): number => (size === 'all' || index < 0 ? 1 : Math.floor(index / size) + 1);

/** The page numbers to offer: the first, the last and those around the current one; null = some are left out. */
export function pageNumbers(page: number, pages: number): Array<number | null> {
  const wanted = Array.from({ length: pages }, (_, index) => index + 1).filter((n) => pages <= 7 || n === 1 || n === pages || Math.abs(n - page) <= 1);
  return wanted.flatMap((n, index) => {
    const before = wanted[index - 1];
    // One missing number is shown itself, not as a gap.
    if (before === undefined || n - before === 1) return [n];
    return n - before === 2 ? [n - 1, n] : [null, n];
  });
}
