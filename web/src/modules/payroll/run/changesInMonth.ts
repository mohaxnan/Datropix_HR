import type { PayLine, Payslip } from '../payrollTypes';

export type SalaryChangeOfMonth = NonNullable<Payslip['facts']['salary_changes']>[number];
type SalaryRecord = SalaryChangeOfMonth['recorded'][number];

/** The changes inside the month that moved what these lines pay; `code` = the item itself, when it has no line. */
export function changesBehind(facts: Pick<Payslip['facts'], 'salary_changes'>, lines: ReadonlyArray<Pick<PayLine, 'code' | 'kind' | 'of_code'>>): SalaryChangeOfMonth[] {
  const codes = new Set(lines.filter(({ kind }) => kind === 'EARNING').map(({ code, of_code }) => of_code ?? code));
  return (facts.salary_changes ?? []).filter(({ items }) => items.some(({ code }) => codes.has(code)));
}

/**
 * Who entered this change, from the one payslip that was read for it. None when that payslip is of a later calculation with other
 * amounts: then it is another change. Names are not compared: only the one payslip names an allowance outside the company's list (q1126-1).
 */
export function recordsOf(read: Pick<Payslip, 'facts'>, change: SalaryChangeOfMonth): SalaryRecord[] {
  const same = (read.facts.salary_changes ?? []).find(({ effective_from }) => effective_from === change.effective_from);
  const amounts = ({ items }: SalaryChangeOfMonth) => JSON.stringify(items.map(({ code, before, now }) => [code, before, now]));
  return same && amounts(same) === amounts(change) ? same.recorded : [];
}
