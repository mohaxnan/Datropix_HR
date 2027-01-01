import { itemKey } from '../../payrollModel';
import type { Payslip, PayslipSource } from '../../payrollTypes';

/** The columns of the table that loans fill. Apart from the drawer, which is read later. */
const LOAN_ITEMS: ReadonlySet<string> = new Set(['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:ADVANCE_RECOVERY', 'DEDUCTION:SALARY_ADVANCE']);
export const isLoanItem = (item: string): boolean => LOAN_ITEMS.has(item);

const loanSources = (payslip: Payslip) => (payslip.facts.sources ?? []).filter((source) => source.record_kind === 'LOAN' && isLoanItem(`DEDUCTION:${source.code}`));

type LoanType = NonNullable<PayslipSource['loan_type']>;
/** The name of the type of loan behind each line code of the run. A code with two names keeps the name of its line. */
export function loanNames(payslips: readonly Payslip[]): ReadonlyMap<string, LoanType> {
  const names = new Map<string, LoanType | null>();
  for (const { code, loan_type: type } of payslips.flatMap(loanSources)) {
    if (!type) continue;
    const before = names.get(code);
    names.set(code, before === undefined || before?.name_ar === type.name_ar ? type : null);
  }
  return new Map([...names].filter((entry): entry is [string, LoanType] => entry[1] !== null));
}

/** Does this payslip take an installment of a loan? */
export const takesLoan = (payslip: Payslip): boolean => loanSources(payslip).length > 0;

/**
 * What the loans of the person take in this payslip: the part of every loan as the server gives it, so an advance that
 * somebody took back by hand is not counted. A payslip without these parts has only its lines.
 */
export function loanTotal(payslip: Payslip): number {
  const parts = loanSources(payslip);
  if (parts.length > 0 && parts.every(({ amount }) => amount !== null)) return parts.reduce((sum, { amount }) => sum + (amount ?? 0), 0);
  const codes = new Set(parts.map(({ code }) => `DEDUCTION:${code}`));
  return payslip.lines.filter((line) => (parts.length > 0 ? codes.has(itemKey(line)) : itemKey(line) === 'DEDUCTION:LOAN_INSTALLMENT')).reduce((sum, line) => sum + line.amount, 0);
}
