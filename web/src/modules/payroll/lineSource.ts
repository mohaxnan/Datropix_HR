import { overtimeMinutes } from './overtimeHours';
import { ENTRY_TYPES } from './payrollModel';
import type { PayLine, Payslip, RunEntry } from './payrollTypes';

/** Where an amount of a payslip comes from: the place to look when it is wrong. */
export type LineSource = 'contract' | 'formula' | 'component' | 'attendance' | 'leave' | 'loan' | 'penalty' | 'custody' | 'hold' | 'gosi' | 'entered' | 'sheet' | 'sheetAndEntered' | 'difference' | 'correction' | 'earlierMonth';

const BY_CODE: Readonly<Record<string, LineSource>> = {
  BASIC: 'contract',
  HOUSING: 'contract',
  OTHER: 'contract',
  ABSENCE: 'attendance',
  LATE: 'attendance',
  EARLY_LEAVE: 'attendance',
  SHORT_HOURS: 'attendance',
  MISSING_PUNCH: 'attendance',
  UNPAID_LEAVE: 'leave',
  SICK_LEAVE_REDUCED: 'leave',
  LOAN_INSTALLMENT: 'loan',
  SALARY_ADVANCE: 'loan',
  ADVANCE_RECOVERY: 'loan',
  LOAN_PAYOUT: 'loan',
  DISCIPLINARY_DEDUCTION: 'penalty',
  SUSPENSION_UNPAID: 'penalty',
  DISCIPLINARY_REFUND: 'penalty',
  CUSTODY_DAMAGE: 'custody',
  SALARY_HELD: 'hold',
  GOSI_EMPLOYEE: 'gosi',
  GOSI_EMPLOYER: 'gosi',
};

/** A part of a component that the run shows on a line of its own: the days before joining, those of annual leave, and those before a salary change. */
const PARTS: ReadonlySet<string> = new Set(['JOINER_DIFFERENCE_BASIC', 'JOINER_DIFFERENCE_ALLOWANCE', 'PAID_LEAVE_BASIC', 'PAID_LEAVE_ALLOWANCE', 'SALARY_CHANGE_BASIC', 'SALARY_CHANGE_ALLOWANCE']);
export const isPartOfComponent = (code: string): boolean => PARTS.has(code);

/** Codes only an entry of the month can have, also after that entry was deleted. */
const ENTERED: ReadonlySet<string> = new Set([
  // Hours entered in the run, unless the facts say that the attendance sheet pays some (T-0149).
  'OVERTIME',
  'ADDITION',
  'DEDUCTION',
  'WORK_DAYS_ADDED',
  'WORK_DAYS_DEDUCTED',
  ...ENTRY_TYPES.ADDITION,
  ...ENTRY_TYPES.DEDUCTION.filter((code) => code !== 'ADVANCE_RECOVERY'),
]);

type Line = Pick<PayLine, 'code' | 'kind' | 'name_ar'> & Partial<Pick<PayLine, 'formula' | 'of_code'>>;

/** The employee's entries behind a line. `entries` = those that were in the calculation. What is paid outside the run is in no line. */
export function entriesOfLine(line: Pick<PayLine, 'code' | 'kind'>, entries: readonly RunEntry[]): RunEntry[] {
  return entries.filter((entry) => entry.code === line.code && entry.payment_way !== 'OUTSIDE_RUN' && (entry.kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING') === line.kind);
}

export function lineSource(line: Line, entries: readonly RunEntry[], facts?: Payslip['facts']): LineSource {
  if (line.code === 'OVERTIME' && facts) {
    const { sheet, entered: typed } = overtimeMinutes(facts);
    if (sheet > 0) return typed > 0 ? 'sheetAndEntered' : 'sheet';
  }
  // One line per earlier month, with the month in its code and its name (P7 of the card).
  if (line.code.startsWith('ATTENDANCE_DIFFERENCE')) return 'difference';
  if (line.code === 'CORRECTION_ADDED' || line.code === 'CORRECTION_DEDUCTED') return 'correction';
  // It has the month in its name, and nobody typed it.
  if (line.code === 'EARLIER_MONTH_PAY') return 'earlierMonth';
  // It has the name of the type of loan, and nobody typed it.
  if (line.code === 'LOAN_PAYOUT') return 'loan';
  // First: an advance taken back by hand has the code of the loans module.
  if (entriesOfLine(line, entries).length > 0 || ENTERED.has(line.code) || line.name_ar) return 'entered';
  const source = BY_CODE[(isPartOfComponent(line.code) && line.of_code) || line.code] ?? 'component';
  // Housing by a formula; raised to the contract, the amount is the contract's (ADR-0018, amendment 2).
  return source === 'contract' && line.formula && line.formula.raised_to == null ? 'formula' : source;
}
