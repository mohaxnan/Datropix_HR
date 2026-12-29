import { type RunItem, itemKey, runItems } from './payrollModel';
import type { Payslip, RunColumn, RunColumns, RunGroupTotals } from './payrollTypes';
import type { RowFact } from './runSelectionModel';
import { type ColumnId, EXTRA_COLUMNS, type ExtraColumn, type ItemColumn, type TotalColumn, isItemColumn } from './tableView';

// The run's table as a payroll officer reads it (T-0235): one column per item of the run, grouped under its bands.
// Which earning is salary and which an addition is the server's word (`RunColumn.group`, slice 2 server): never guessed here.

/**
 * `fixedPay` + `additions` when the server sent the group of every earning; otherwise the one band `earnings` that ends
 * with the gross, as before the server knew the groups. `facts` and `extra` hold only what the reader added.
 */
export const BANDS = ['facts', 'fixedPay', 'additions', 'earnings', 'deductions', 'extra', 'payment'] as const;
export type Band = (typeof BANDS)[number];

export interface BandColumns {
  band: Band;
  columns: ColumnId[];
}

export interface GroupedItems {
  earnings: RunItem[];
  deductions: RunItem[];
  /** The earnings by the server's group; null when any earning came without one (an older server, or `/columns` not read). */
  split: { fixedPay: RunItem[]; additions: RunItem[] } | null;
}

/** The items that are columns of their own: every earning and every deduction (loans, penalties, GOSI…), never the employer's share. */
export function groupedItems(
  payslips: ReadonlyArray<Pick<Payslip, 'lines'>>,
  order: ReadonlyArray<Pick<RunColumn, 'code' | 'kind' | 'group'>>,
): GroupedItems {
  const items = runItems(payslips, order).filter((item) => isItemColumn(itemKey(item)));
  const earnings = items.filter((item) => item.kind === 'EARNING');
  const groupOf = new Map(order.map((column) => [itemKey(column), column.group]));
  const fixedPay = earnings.filter((item) => groupOf.get(itemKey(item)) === 'FIXED_PAY');
  const additions = earnings.filter((item) => groupOf.get(itemKey(item)) === 'ADDITION');
  return {
    earnings,
    deductions: items.filter((item) => item.kind === 'DEDUCTION'),
    split: fixedPay.length + additions.length === earnings.length ? { fixedPay, additions } : null,
  };
}

const EXTRA_BAND: readonly ExtraColumn[] = ['gross', 'employer', 'diff'];

/**
 * The bands with their columns, in the order they stand: each band of amounts ends with its total, and the net stands
 * last, alone, so that it can stay in view. `added` is what the reader wants beside the items, in his order: facts about
 * the employee stand first; the gross, the employer's share and the difference from last month before the net. `hidden`
 * items have no column; the total of their band stays and holds them.
 */
export function groupedColumns(
  items: Pick<GroupedItems, 'earnings' | 'deductions'> & { split?: GroupedItems['split'] },
  added: readonly ExtraColumn[],
  hidden: readonly ItemColumn[] = [],
): BandColumns[] {
  const keys = (list: readonly RunItem[]) => list.map((item) => itemKey(item)).filter(isItemColumn).filter((id) => !hidden.includes(id));
  const earnings: BandColumns[] = items.split
    ? [
        { band: 'fixedPay', columns: [...keys(items.split.fixedPay), 'fixedPay'] },
        { band: 'additions', columns: [...keys(items.split.additions), 'additionTotal'] },
      ]
    : [{ band: 'earnings', columns: [...keys(items.earnings), 'gross'] }];
  const bands: BandColumns[] = [
    { band: 'facts', columns: added.filter((id) => !EXTRA_BAND.includes(id)) },
    ...earnings,
    { band: 'deductions', columns: [...keys(items.deductions), 'deductionTotal'] },
    // Without the server's groups the gross ends the earnings already.
    { band: 'extra', columns: added.filter((id) => EXTRA_BAND.includes(id) && (id !== 'gross' || !!items.split)) },
    { band: 'payment', columns: ['net'] },
  ];
  return bands.filter(({ columns }) => columns.length > 0);
}

/**
 * What the reader can add to the grouped table of this run: the facts the server sends about the people, the gross
 * (`split`: not a column already), and the difference from last month, unless the run is known to have no month to
 * compare with. `previous` null = not known yet (loading or failed): the place stays, so nothing jumps.
 */
export function extraOffered(facts: readonly RowFact[], previous: boolean | null, split = true, employer = split): ExtraColumn[] {
  return EXTRA_COLUMNS.filter((id) => (id === 'diff' ? previous !== false : id === 'gross' ? split : id === 'employer' ? split && employer : facts.includes(id)));
}

/**
 * The run's sums by group as the server sent them with these columns (q563-1: the page never splits the gross
 * itself). Null while they are not there: no columns yet, the columns of another run, or an older server.
 */
export function runGroupTotals(columns: Pick<RunColumns, 'run_id' | 'totals'> | null | undefined, runId: string): RunGroupTotals | null {
  return columns?.run_id === runId ? (columns.totals ?? null) : null;
}

/** The server's sums of each payslip by employee; empty without them. */
export function rowGroupTotals(columns: Pick<RunColumns, 'rows'> | null | undefined): ReadonlyMap<string, RunGroupTotals> {
  return new Map((columns?.rows ?? []).map((row) => [row.employee_id, row.totals]));
}

const GROUP_OF: Readonly<Record<TotalColumn, keyof RunGroupTotals>> = {
  fixedPay: 'fixed_pay',
  additionTotal: 'additions',
  gross: 'gross',
  deductionTotal: 'deductions',
  employer: 'employer',
};

/** A total column of the server's sums (of the run, or of one payslip). */
export const groupTotal = (id: TotalColumn, totals: RunGroupTotals): number => totals[GROUP_OF[id]];

/**
 * The amount of a total column for one payslip, in halalas, always as the server wrote it: its group sums when they
 * came, else the payslip's own gross and deductions; salary and additions are unknown without the groups.
 */
export function totalAmount(
  id: TotalColumn,
  payslip: Pick<Payslip, 'gross_amount' | 'deduction_amount'>,
  groups: RunGroupTotals | undefined,
): number | undefined {
  if (groups) return groupTotal(id, groups);
  if (id === 'gross') return payslip.gross_amount;
  return id === 'deductionTotal' ? payslip.deduction_amount : undefined;
}
