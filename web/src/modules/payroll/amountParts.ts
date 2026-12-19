import { itemGroupOf, itemKey } from './payrollModel';
import type { PayLine, Payslip, RunTableColumn } from './payrollTypes';
import { type ColumnId, isItemColumn, isTotalColumn } from './tableView';

// What an amount of the run's table is made of, and the table as the server writes it to a file (T-0201 slice 2).

/** A column whose cells are sums of payslip lines; `net` and `diff` are calculated from others. */
export function linesOf(lines: readonly PayLine[], column: string): PayLine[] {
  return lines.filter((line) => {
    if (isItemColumn(column)) return itemKey(line) === column;
    if (column === 'allowances' || column === 'deductions') return itemGroupOf(line) === column;
    if (column === 'gross') return line.kind === 'EARNING';
    if (column === 'deductionTotal') return line.kind === 'DEDUCTION';
    if (column === 'gosi') return line.kind === 'DEDUCTION' && itemGroupOf(line) === null;
    if (column === 'basic') return line.kind === 'EARNING' && line.code === 'BASIC';
    return column === 'overtime' && line.kind === 'EARNING' && line.code === 'OVERTIME';
  });
}

/** One item over several payslips. */
export interface ItemSum {
  line: PayLine;
  people: number;
  amount: number;
}

/** The items of `pick`ed lines over all `payslips`, in the order they come. Halalas are added as integers. */
export function itemSums(payslips: ReadonlyArray<Pick<Payslip, 'lines'>>, pick: (lines: readonly PayLine[]) => PayLine[]): ItemSum[] {
  const sums = new Map<string, ItemSum>();
  for (const payslip of payslips) {
    const counted = new Set<string>();
    for (const line of pick(payslip.lines)) {
      const key = itemKey(line);
      const sum = sums.get(key) ?? { line, people: 0, amount: 0 };
      sum.amount += line.amount;
      if (!counted.has(key)) sum.people += 1;
      counted.add(key);
      sums.set(key, sum);
    }
  }
  return [...sums.values()];
}

const API_COLUMNS = {
  department: 'DEPARTMENT',
  jobTitle: 'JOB_TITLE',
  nationality: 'NATIONALITY',
  payment: 'PAYMENT_METHOD',
  workDays: 'WORK_DAYS',
  basic: 'BASIC',
  allowances: 'ALLOWANCES',
  overtime: 'OVERTIME',
  deductions: 'DEDUCTIONS',
  gosi: 'GOSI',
  net: 'NET',
  diff: 'DIFFERENCE',
} as const;

/**
 * The columns on screen, in their order, as the server knows them. The totals of the grouped table have no column in
 * the file yet: its items and the net are there (T-0235 slice 2 asks the server for the totals and the bands).
 */
export const fileColumns = (shown: readonly ColumnId[]): RunTableColumn[] =>
  shown.flatMap((id): RunTableColumn[] => {
    if (isTotalColumn(id)) return [];
    if (!isItemColumn(id)) return [{ column: API_COLUMNS[id] }];
    const at = id.indexOf(':');
    return [{ column: 'ITEM', code: id.slice(at + 1), kind: id.slice(0, at) as 'EARNING' | 'DEDUCTION' }];
  });
