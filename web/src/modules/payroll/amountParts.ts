import { isAllowance } from './groupedTable';
import { isBasicPay, itemGroupOf, itemKey, withName } from './payrollModel';
import type { PayLine, Payslip, RunColumnGroup, RunTableColumn, TableColumnName } from './payrollTypes';
import { type ColumnId, isItemColumn, loanTypeOf, wholeItem } from './tableView';

// What an amount of the run's table is made of, and the table as the server writes it to a file (T-0201 slice 2).

/** The server's group of each item of the run, by `itemKey` (from `/columns`). */
export type ItemGroups = ReadonlyMap<string, RunColumnGroup | undefined>;

/**
 * A column whose cells are sums of payslip lines; `net` and `diff` are calculated from others. The salary and the
 * additions are the lines of the server's group (`groups`); without the groups they have no lines to show.
 */
export function linesOf(lines: readonly PayLine[], column: string, groups?: ItemGroups): PayLine[] {
  return lines.filter((line) => {
    if (isItemColumn(column)) return itemKey(line) === column;
    if (column === 'fixedPay') return line.kind === 'EARNING' && groups?.get(itemKey(line)) === 'FIXED_PAY';
    if (column === 'allowanceTotal') return line.kind === 'EARNING' && groups?.get(itemKey(line)) === 'FIXED_PAY' && isAllowance(line);
    if (column === 'additionTotal') return line.kind === 'EARNING' && groups?.get(itemKey(line)) === 'ADDITION';
    if (column === 'allowances' || column === 'deductions') return itemGroupOf(line) === column;
    if (column === 'employer') return line.kind === 'EMPLOYER';
    if (column === 'gross') return line.kind === 'EARNING';
    if (column === 'deductionTotal') return line.kind === 'DEDUCTION';
    if (column === 'gosi') return line.kind === 'DEDUCTION' && itemGroupOf(line) === null;
    if (column === 'basic') return line.kind === 'EARNING' && isBasicPay(line);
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
      sum.line = withName(sum.line, line);
      sum.amount += line.amount;
      if (!counted.has(key)) sum.people += 1;
      counted.add(key);
      sums.set(key, sum);
    }
  }
  return [...sums.values()];
}

/** `employer`, the total of the allowances, the cost and three facts have no column in the server's file; the employee number always stands first in it. */
const API_COLUMNS: Partial<Record<Exclude<ColumnId, `${string}:${string}`>, TableColumnName>> = {
  fixedPay: 'FIXED_PAY_TOTAL',
  additionTotal: 'ADDITIONS_TOTAL',
  gross: 'GROSS',
  deductionTotal: 'DEDUCTIONS_TOTAL',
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
  outsideRun: 'OUTSIDE_RUN',
};

/**
 * The columns on screen, in their order, as the server knows them; the totals too, which the server adds itself.
 * The file has the band row above its head (the server's groups), so nothing about the bands is sent.
 */
export const fileColumns = (shown: readonly ColumnId[]): RunTableColumn[] =>
  shown.flatMap((id): RunTableColumn[] => {
    if (!isItemColumn(id)) return API_COLUMNS[id] ? [{ column: API_COLUMNS[id] }] : [];
    const [kind, item] = wholeItem(id).split(':') as ['EARNING' | 'DEDUCTION', string];
    const [code, part] = item.split('/') as [string, RunTableColumn['part']];
    const type = loanTypeOf(id);
    return [{ column: 'ITEM', code, kind, ...(part ? { part } : {}), ...(type === 'rest' ? { loan_type_rest: true } : type ? { loan_type_id: type } : {}) }];
  });

/** The columns on screen that the file cannot have. */
export const notInFile = (shown: readonly ColumnId[]): ColumnId[] => shown.filter((id) => !isItemColumn(id) && id !== 'code' && !API_COLUMNS[id]);
