import { ENTRY_TYPES } from './payrollModel';
import type { PayLine, RunEntry } from './payrollTypes';

/** Where an amount of a payslip comes from: the place to look when it is wrong. */
export type LineSource = 'contract' | 'component' | 'attendance' | 'leave' | 'loan' | 'penalty' | 'custody' | 'gosi' | 'entered';

const BY_CODE: Readonly<Record<string, LineSource>> = {
  BASIC: 'contract',
  HOUSING: 'contract',
  OTHER: 'contract',
  ABSENCE: 'attendance',
  LATE: 'attendance',
  UNPAID_LEAVE: 'leave',
  SICK_LEAVE_REDUCED: 'leave',
  LOAN_INSTALLMENT: 'loan',
  SALARY_ADVANCE: 'loan',
  ADVANCE_RECOVERY: 'loan',
  DISCIPLINARY_DEDUCTION: 'penalty',
  SUSPENSION_UNPAID: 'penalty',
  DISCIPLINARY_REFUND: 'penalty',
  CUSTODY_DAMAGE: 'custody',
  GOSI_EMPLOYEE: 'gosi',
  GOSI_EMPLOYER: 'gosi',
};

/** Codes only an entry of the month can have, also after that entry was deleted. */
const ENTERED: ReadonlySet<string> = new Set([
  // Overtime is paid from the hours entered in the run; attendance alone pays none.
  'OVERTIME',
  'ADDITION',
  'DEDUCTION',
  'WORK_DAYS_ADDED',
  'WORK_DAYS_DEDUCTED',
  ...ENTRY_TYPES.ADDITION,
  ...ENTRY_TYPES.DEDUCTION.filter((code) => code !== 'ADVANCE_RECOVERY'),
]);

type Line = Pick<PayLine, 'code' | 'kind' | 'name_ar'>;

/** The employee's entries behind a line. `entries` = those that were in the calculation. */
export function entriesOfLine(line: Pick<PayLine, 'code' | 'kind'>, entries: readonly RunEntry[]): RunEntry[] {
  return entries.filter((entry) => entry.code === line.code && (entry.kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING') === line.kind);
}

export function lineSource(line: Line, entries: readonly RunEntry[]): LineSource {
  // First: an advance taken back by hand has the code of the loans module.
  if (entriesOfLine(line, entries).length > 0 || ENTERED.has(line.code) || line.name_ar) return 'entered';
  return BY_CODE[line.code] ?? 'component';
}
