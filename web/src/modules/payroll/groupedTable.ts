import { lineSource } from './lineSource';
import { type RunItem, itemKey, runItems } from './payrollModel';
import type { Payslip, RunColumn, RunEntry } from './payrollTypes';
import type { RowFact } from './runSelectionModel';
import { type ColumnId, EXTRA_COLUMNS, type ExtraColumn, type ItemColumn, isItemColumn } from './tableView';

// The run's table as a payroll officer reads it (T-0235): one column per item of the run, grouped under four bands.

export const BANDS = ['employee', 'earnings', 'deductions', 'payment'] as const;
export type Band = (typeof BANDS)[number];

export interface BandColumns {
  band: Band;
  columns: ColumnId[];
}

/** The items that are columns of their own: every earning and every deduction (loans, penalties, GOSI…), never the employer's share. */
export function groupedItems(
  payslips: ReadonlyArray<Pick<Payslip, 'lines'>>,
  order: ReadonlyArray<Pick<RunColumn, 'code' | 'kind'>>,
): { earnings: RunItem[]; deductions: RunItem[] } {
  const items = runItems(payslips, order).filter((item) => isItemColumn(itemKey(item)));
  return {
    earnings: items.filter((item) => item.kind === 'EARNING'),
    deductions: items.filter((item) => item.kind === 'DEDUCTION'),
  };
}

/**
 * The bands with their columns, in the order they stand: each band of amounts ends with its total. `facts` are the
 * facts about the employee the reader added, in his order; the payment method stands in the payment band, and the
 * difference from last month after the net it compares.
 */
export function groupedColumns(
  items: { earnings: readonly RunItem[]; deductions: readonly RunItem[] },
  { facts, payment, diff = false }: { facts: readonly ColumnId[]; payment: boolean; diff?: boolean },
): BandColumns[] {
  const keys = (list: readonly RunItem[]) => list.map((item) => itemKey(item)).filter(isItemColumn);
  const bands: BandColumns[] = [
    { band: 'employee', columns: [...facts] },
    { band: 'earnings', columns: [...keys(items.earnings), 'gross'] },
    { band: 'deductions', columns: [...keys(items.deductions), 'deductionTotal'] },
    { band: 'payment', columns: ['net', ...(diff ? (['diff'] as const) : []), ...(payment ? (['payment'] as const) : [])] },
  ];
  return bands.filter(({ columns }) => columns.length > 0);
}

/**
 * What the reader can add to the grouped table of this run: the facts the server sends about the people (never the
 * payment method, it is in the table already) and the difference from last month, unless the run is known to have no
 * month to compare with. `previous` null = not known yet (loading or failed): the place stays, so nothing jumps.
 */
export function extraOffered(facts: readonly RowFact[], previous: boolean | null): ExtraColumn[] {
  return EXTRA_COLUMNS.filter((id) => (id === 'diff' ? previous !== false : facts.includes(id)));
}

/**
 * The earnings of the run split in two: the salary of the contract and its fixed components, and what was added this
 * month (overtime, entries, differences of earlier months, corrections). Read from the run's `columns`, whose earnings
 * add up exactly to the run's gross total. Null when the run has no columns yet.
 */
export function salaryAndAdditions(
  columns: readonly Pick<RunColumn, 'code' | 'kind' | 'amount'>[] | null,
  entries: readonly RunEntry[],
): { salaries: number; additions: number } | null {
  if (!columns || columns.length === 0) return null;
  let salaries = 0;
  let additions = 0;
  for (const column of columns) {
    if (column.kind !== 'EARNING') continue;
    // The printed name is no sign of an entry here: every column carries one.
    const source = lineSource({ code: column.code, kind: column.kind, name_ar: null }, entries);
    if (source === 'contract' || source === 'component') salaries += column.amount;
    else additions += column.amount;
  }
  return { salaries, additions };
}

/** The total of an item column or of a band's total for one payslip, in halalas. */
export function groupedAmount(
  id: ItemColumn | 'gross' | 'deductionTotal',
  payslip: Pick<Payslip, 'gross_amount' | 'deduction_amount'>,
  amounts: ReadonlyMap<string, number>,
): number | undefined {
  if (id === 'gross') return payslip.gross_amount;
  if (id === 'deductionTotal') return payslip.deduction_amount;
  return amounts.get(id);
}
