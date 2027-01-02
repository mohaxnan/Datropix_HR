import { byHandSums } from './overtimeHours';
import { type Parted, type RunItem, isBasicPay, itemKey, runItems } from './payrollModel';
import type { PayLine, Payslip, RunColumn, RunColumns, RunGroupTotals } from './payrollTypes';
import type { RowFact } from './runSelectionModel';
import { type ColumnId, EXTRA_COLUMNS, type ExtraColumn, type ItemColumn, type TableDesign, type TotalColumn, isFactColumn, isItemColumn } from './tableView';

// The run's table as a payroll officer reads it (T-0235): one column per item of the run, grouped under its bands.
// Which earning is salary and which an addition is the server's word (`RunColumn.group`, slice 2 server): never guessed here.

/**
 * The bands of both looks (T-0278 S8). The old one: the salary with its allowances, the additions, every deduction. The
 * new one has the allowances, the loans and the social insurance apart. Without the group of every earning there is one
 * band `earnings` that ends with the gross, as before the server knew the groups. `facts`, `payInfo` and `extra` hold
 * only what stands beside the amounts; `payment` stays in view.
 */
export const BANDS = ['facts', 'fixedPay', 'salary', 'allowances', 'additions', 'earnings', 'deductions', 'loans', 'insurance', 'payInfo', 'extra', 'payment'] as const;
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
  order: ReadonlyArray<Pick<RunColumn, 'code' | 'kind' | 'group'> & Parted>,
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

export const isAllowance = (item: Pick<RunItem, 'code'> & Parted): boolean => !isBasicPay(item);
const LOANS: ReadonlySet<string> = new Set(['LOAN_INSTALLMENT', 'SALARY_ADVANCE', 'ADVANCE_RECOVERY']);
/** A loan paid out with the salary: an addition for the server, and a column of the loans in the new look. */
export const isPayout = (item: Pick<RunItem, 'code'>): boolean => item.code === 'LOAN_PAYOUT';
const INSURANCE = 'GOSI_EMPLOYEE';

const PAY_INFO: readonly ExtraColumn[] = ['bank', 'account', 'payment'];
/** What stands beside the two shares of the social insurance. The establishment is a fact of the employee in the old look. */
const OF_INSURANCE: readonly ExtraColumn[] = ['employer', 'insurableWage', 'insuranceTotal', 'establishment'];
export const isPayInfo = (id: ExtraColumn): boolean => PAY_INFO.includes(id);
/** In the new look the days paid stand in the salary group, and everything about the insurance in its own. */
export const inBandOf = (band: Band, ids: readonly ExtraColumn[]): ExtraColumn[] =>
  band === 'salary' ? ids.filter((id) => id === 'workDays') : band === 'insurance' ? OF_INSURANCE.filter((id) => ids.includes(id)) : [];
export const EXTRA_BAND: readonly ExtraColumn[] = ['outsideRun', 'diff', 'notes', 'payslip'];
const SUMMARY: readonly ExtraColumn[] = ['gross', 'cost'];
const APART: readonly ExtraColumn[] = [...PAY_INFO, ...EXTRA_BAND, ...SUMMARY, ...OF_INSURANCE.filter((id) => !isFactColumn(id))];

/**
 * The bands with their columns, in the order they stand: each band of money ends with its total, and the net stands in
 * the last one, so that it can stay in view. `added` is what stands beside the items, in the reader's order: facts about
 * the employee first; how he is paid and his payslip before the summary. `hidden` items have no column; the total of
 * their band stays and holds them. In the new look the total of the deductions also holds the loans and the insurance, and that of the additions the loans paid out.
 */
export function groupedColumns(
  items: Pick<GroupedItems, 'earnings' | 'deductions'> & { split?: GroupedItems['split'] },
  added: readonly ExtraColumn[],
  hidden: readonly ItemColumn[] = [],
  design: TableDesign = 'old',
): BandColumns[] {
  const keys = (list: readonly RunItem[]) => list.map((item) => itemKey(item)).filter(isItemColumn).filter((id) => !hidden.includes(id));
  const has = (id: ExtraColumn): ExtraColumn[] => (added.includes(id) ? [id] : []);
  const { split, deductions } = items;
  const apart = design === 'new' && !!split;
  const isLoan = ({ code }: RunItem) => LOANS.has(code);
  const money: BandColumns[] = !split
    ? [
        { band: 'earnings', columns: [...keys(items.earnings), 'gross'] },
        { band: 'deductions', columns: [...keys(deductions), 'deductionTotal'] },
      ]
    : !apart
      ? [
          { band: 'fixedPay', columns: [...keys(split.fixedPay), 'fixedPay'] },
          { band: 'additions', columns: [...keys(split.additions), 'additionTotal'] },
          { band: 'deductions', columns: [...keys(deductions), 'deductionTotal'] },
        ]
      : [
          { band: 'salary', columns: [...inBandOf('salary', added), ...keys(split.fixedPay.filter((item) => !isAllowance(item)))] },
          { band: 'allowances', columns: [...keys(split.fixedPay.filter(isAllowance)), 'allowanceTotal'] },
          { band: 'additions', columns: [...keys(split.additions.filter((item) => !isPayout(item))), 'additionTotal'] },
          { band: 'deductions', columns: [...keys(deductions.filter((item) => !isLoan(item) && item.code !== INSURANCE)), 'deductionTotal'] },
          { band: 'loans', columns: [...keys(split.additions.filter(isPayout)), ...keys(deductions.filter(isLoan))] },
          { band: 'insurance', columns: [...keys(deductions.filter(({ code }) => code === INSURANCE)), ...inBandOf('insurance', added)] },
        ];
  const bands: BandColumns[] = [
    { band: 'facts', columns: added.filter((id) => !APART.includes(id) && !(apart && (id === 'workDays' || id === 'establishment'))) },
    ...money,
    { band: 'payInfo', columns: added.filter((id) => PAY_INFO.includes(id)) },
    { band: 'extra', columns: [...(apart ? [] : OF_INSURANCE.filter((id) => APART.includes(id) && added.includes(id))), ...added.filter((id) => EXTRA_BAND.includes(id))] },
    // Without the server's groups the gross ends the earnings already.
    { band: 'payment', columns: [...(split ? has('gross') : []), 'net', ...has('cost')] },
  ];
  return bands.filter(({ columns }) => columns.length > 0);
}

/**
 * What can stand beside the items in the grouped table of this run: the facts the server sends about the people, the
 * payslip, the social insurance of a run that has any, the gross and the cost (`split`: the server's groups are there), and the difference from last month, unless the run is known to have no month to
 * compare with; and what is paid by hand when somebody has such an addition (`outside`). `previous` null = not known yet (loading or failed): the place stays, so nothing jumps.
 */
export function extraOffered(facts: readonly RowFact[], previous: boolean | null, split = true, insured = false, outside = false, notes = false): ExtraColumn[] {
  return EXTRA_COLUMNS.filter((id) => (id === 'insurableWage' || id === 'insuranceTotal' ? insured : id === 'outsideRun' ? outside : id === 'notes' ? notes : isFactColumn(id) ? facts.includes(id) : id === 'diff' ? previous !== false : id === 'payslip' || split));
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

type OfPayslip = 'insurableWage' | 'insuranceTotal' | 'outsideRun';
export const isOfPayslip = (id: TotalColumn): id is OfPayslip => id === 'insurableWage' || id === 'insuranceTotal' || id === 'outsideRun';

const GROUP_OF: Readonly<Record<Exclude<TotalColumn, 'allowanceTotal' | 'cost' | OfPayslip>, keyof RunGroupTotals>> = {
  fixedPay: 'fixed_pay',
  additionTotal: 'additions',
  gross: 'gross',
  deductionTotal: 'deductions',
  employer: 'employer',
};

/**
 * The amount of a total column by the server's sums (of the run, or of one payslip). `lines` = the items those sums are
 * made of: an older server does not send the allowances, which follow from them.
 */
export function groupTotal(id: Exclude<TotalColumn, OfPayslip>, totals: RunGroupTotals, lines?: ReadonlyArray<Pick<PayLine, 'code' | 'kind' | 'amount'>>): number | undefined {
  // An older server sends neither the cost nor the sums of the loans: its cost was this.
  if (id === 'cost') return totals.cost ?? totals.net + totals.employer;
  if (id !== 'allowanceTotal') return totals[GROUP_OF[id]];
  if (totals.allowances !== undefined) return totals.allowances;
  if (!lines || (lines.length === 0 && totals.fixed_pay !== 0)) return undefined;
  return lines.filter((line) => line.kind === 'EARNING' && !isAllowance(line)).reduce((left, line) => left - line.amount, totals.fixed_pay);
}

/** The lines of this payslip were not sent although it has pay: what is not known must never look like nothing. */
export const isWithheld = ({ lines, gross_amount: gross }: Pick<Payslip, 'lines' | 'gross_amount'>): boolean => lines.length === 0 && gross !== 0;

/**
 * The amount of a total column for one payslip, in halalas: the server's group sums when they came, else the payslip's
 * own gross and deductions; the others are unknown without the groups. Somebody without social insurance has no insurable
 * wage, and shares of nothing.
 */
export function totalAmount(
  id: TotalColumn,
  payslip: Pick<Payslip, 'gross_amount' | 'deduction_amount' | 'lines' | 'social_insurance'> & { facts?: Pick<Payslip['facts'], 'outside_run'> },
  groups: RunGroupTotals | undefined,
): number | undefined {
  if (id === 'insurableWage') return payslip.social_insurance?.insurable_wage ?? undefined;
  if (id === 'outsideRun') return byHandSums(payslip.facts?.outside_run).toPay;
  if (id === 'insuranceTotal') return payslip.social_insurance?.total ?? 0;
  if (groups) return groupTotal(id, groups, payslip.lines);
  if (id === 'gross') return payslip.gross_amount;
  return id === 'deductionTotal' ? payslip.deduction_amount : undefined;
}
