import type { Schemas } from '@datropix/api-client';
import { isTrial } from '../trial/trialModel';
import { itemKey } from '../payrollModel';
import type { PayrollRun, RunAttendance, RunColumn, RunColumns, RunGroupTotals } from '../payrollTypes';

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

// --- the order of the pay items ----------------------------------------------------------------------

/** What a fixed item is, for its place: one of the usual ones, or the company's own. */
export type PayPlace = 'BASIC' | 'HOUSING' | 'TRANSPORT' | 'PHONE' | 'OWN' | 'OTHER';
const PAY_ORDER: readonly PayPlace[] = ['BASIC', 'HOUSING', 'TRANSPORT', 'PHONE', 'OWN', 'OTHER'];
/** The usual codes; a company that made its own name for one of them has a code that says nothing, so the name counts too. */
const PLACE: Readonly<Record<string, PayPlace>> = { BASIC: 'BASIC', HOUSING: 'HOUSING', TRANSPORT: 'TRANSPORT', TRANSPORTATION: 'TRANSPORT', PHONE: 'PHONE', COMMUNICATION: 'PHONE', MOBILE: 'PHONE', OTHER: 'OTHER' };
export const payPlaceOf = ({ code, name_ar: ar, name_en: en }: Pick<RunColumn, 'code' | 'name_ar' | 'name_en'>): PayPlace =>
  PLACE[code] ?? (/نقل|مواصلات/.test(ar) || /transport/i.test(en) ? 'TRANSPORT' : /اتصال|جوال|هاتف/.test(ar) || /phone|mobile|communication/i.test(en) ? 'PHONE' : 'OWN');

/** Where the days shown apart stand among the places of a look, which are whole numbers from the basic pay (0) on: those of the basic pay beside it, those of the allowances after them all. The joiner's difference first, then what he is paid of earlier months, the leave, the change of pay, and last the raises of earlier months. */
const APART_PLACE: Readonly<Record<string, number>> = {
  'EARNING:JOINER_DIFFERENCE_BASIC': 0.3,
  'EARNING:EARLIER_MONTH_PAY/BASIC': 0.4,
  'EARNING:PAID_LEAVE_BASIC': 0.5,
  'EARNING:SALARY_CHANGE_BASIC': 0.7,
  'EARNING:CORRECTION_ADDED/BASIC': 0.8,
  'EARNING:JOINER_DIFFERENCE_ALLOWANCE': 8,
  'EARNING:EARLIER_MONTH_PAY/ALLOWANCES': 8.5,
  'EARNING:PAID_LEAVE_ALLOWANCE': 9,
  'EARNING:SALARY_CHANGE_ALLOWANCE': 10,
  'EARNING:CORRECTION_ADDED/ALLOWANCES': 11,
};
export const apartPlace = (item: Parameters<typeof itemKey>[0]): number | undefined => APART_PLACE[itemKey(item)];

/**
 * The columns with the salary items as people read them: basic, housing, transport, phone, the company's own, and "other"
 * last. The server sends the contract's items first and the rest in payslip order; it has no order of its own to follow.
 * Everything after the salary items stays as it came. Never by amount: a column has one place in every month.
 */
export function inPayOrder(columns: readonly RunColumn[]): RunColumn[] {
  const isPay = ({ group }: RunColumn) => group === 'FIXED_PAY';
  const at = (column: RunColumn) => apartPlace(column) ?? PAY_ORDER.indexOf(payPlaceOf(column));
  const pay = columns.filter(isPay).sort((a, b) => at(a) - at(b));
  return columns.map((column) => (isPay(column) ? pay.shift()! : column));
}

// --- the figures -----------------------------------------------------------------------------------

/**
 * The parts of the equation: earnings + additions − deductions = net. With the employer's share they lead to the cost,
 * but without the loans (`costTotals`).
 */
export type Part = 'earnings' | 'additions' | 'deductions' | 'employer' | 'net' | 'cost';
type Result = 'net' | 'cost';

/** Money lent and money that comes back: part of the additions and deductions, and no cost. */
export interface RunLoanSums {
  paidOut: number;
  takenBack: number;
}

/** An older server does not send the two sums, and its cost holds the loans: zero then, so its parts still add up. */
export const loansOf = (totals: RunGroupTotals): RunLoanSums => ({ paidOut: totals.loan_payouts ?? 0, takenBack: totals.loan_installments ?? 0 });

/** The sums whose parts add up to the cost: the additions without the loans paid out, the deductions without the installments. */
export function costTotals(totals: RunGroupTotals): RunGroupTotals {
  const { paidOut, takenBack } = loansOf(totals);
  return { ...totals, additions: totals.additions - paidOut, deductions: totals.deductions - takenBack };
}

/** The lines of loans, as the server adds them up (`loan_payouts` and `loan_installments` in columns.rs). */
const PAYOUT_ITEMS: ReadonlySet<string> = new Set(['EARNING:LOAN_PAYOUT']);
const INSTALLMENT_ITEMS: ReadonlySet<string> = new Set(['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:ADVANCE_RECOVERY']);

/** The items of the cost: without those of the loans, where the server's `totals` of the same people name their sums. */
export function costItems(columns: readonly RunColumn[], totals: RunGroupTotals): RunColumn[] {
  const { paidOut, takenBack } = loansOf(totals);
  return columns.filter(({ kind, code }) => !(paidOut !== 0 && PAYOUT_ITEMS.has(`${kind}:${code}`)) && !(takenBack !== 0 && INSTALLMENT_ITEMS.has(`${kind}:${code}`)));
}

/** What the people the run pays cost the company, as the server added it, now and in the last run. */
export interface RunCost {
  /** Without the loans (`costTotals`): these parts add up to `amount`. The net is the server's, loans and all. */
  totals: RunGroupTotals;
  amount: number;
  loans: RunLoanSums;
  /** How many people that is. */
  people: number;
  before: { totals: RunGroupTotals; amount: number } | null;
}

/** Null when the server sent no cost: an older one, or a reader who may not see it. Its `change` is of the whole run and never stands beside it. */
export function costOf(summary: Schemas['RunSummary'] | null): RunCost | null {
  if (!summary?.in_run || summary.net_plus_employer == null) return null;
  const { in_run: totals, net_plus_employer: amount, counts, previous } = summary;
  return {
    totals: costTotals(totals),
    amount,
    loans: loansOf(totals),
    people: counts.included - counts.left_out,
    before: previous?.in_run && previous.net_plus_employer != null ? { totals: costTotals(previous.in_run), amount: previous.net_plus_employer } : null,
  };
}

/** An amount of a million riyals or more with one decimal, always ("1.2M", "3.0M"); null = shown whole. */
export function shortSar(halalas: number): string | null {
  const millions = halalas / 100_000_000;
  return Math.abs(millions) < 1 ? null : `${new Intl.NumberFormat('en-US', { minimumFractionDigits: 1, maximumFractionDigits: 1, useGrouping: false }).format(millions)}M`;
}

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

const OF_EARLIER_MONTHS: ReadonlySet<string> = new Set(['EARLIER_MONTH_PAY', 'CORRECTION_ADDED']);
const isOfEarlierMonths = ({ code, kind, amount }: RunColumn) => kind === 'EARNING' && amount !== 0 && OF_EARLIER_MONTHS.has(code);
/** This run has pay of earlier months in its salary and allowances. */
export const hasParts = (columns: readonly RunColumn[]): boolean => columns.some((column) => isOfEarlierMonths(column) && !!column.part);
/**
 * The last run has that pay among the additions, as every run calculated before the lines had a part (q1198-3): its salary
 * and its additions are then no measure for those of a run that has parts.
 */
export const keepsThemInAdditions = (columns: readonly RunColumn[]): boolean => !hasParts(columns) && columns.some(isOfEarlierMonths);

/** One coloured piece of the bar: a part of the equation, or one item of the run. */
export type Segment = { key: string; amount: number } & ({ part: Exclude<Part, Result> } | { item: RunColumns['columns'][number] });

const PARTS = { earnings: ['FIXED_PAY', 'fixed_pay'], additions: ['ADDITION', 'additions'], deductions: ['DEDUCTION', 'deductions'], employer: ['EMPLOYER', 'employer'] } as const;

/** The server's sum of a part. */
export const partTotal = (part: Exclude<Part, Result>, totals: RunGroupTotals): number => totals[PARTS[part][1]];

/** What a part is made of, as the server grouped and added it; an item without an amount is left out. For the cost: `costTotals` and `costItems`. */
export function segmentsOf(part: Part, columns: Pick<RunColumns, 'columns'>, totals: RunGroupTotals): Segment[] {
  if (part === 'net' || part === 'cost') {
    const parts = ['earnings', 'additions', 'deductions', ...(part === 'cost' ? (['employer'] as const) : [])] as const;
    return parts.map((one) => ({ key: one, part: one, amount: partTotal(one, totals) })).filter(({ amount }) => amount !== 0);
  }
  return columns.columns
    .filter((item) => item.group === PARTS[part][0] && item.amount !== 0)
    .map((item) => ({ key: itemKey(item), item, amount: item.amount }));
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
