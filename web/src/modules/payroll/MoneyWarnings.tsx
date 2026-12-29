import type { Payslip } from './payrollTypes';

/**
 * The few warnings that can mean a wrong amount (walk 8, fault 3). The others say what is missing or what the
 * system already did (no IBAN, no punches, a legal cap applied); in most runs everybody has one of those.
 */
const MONEY_WARNINGS: ReadonlySet<string> = new Set([
  'NET_NEGATIVE',
  'NO_CONTRACT',
  'DEDUCTED_DAYS_MAY_REPEAT',
  'UNPAID_DAYS_OVER_EMPLOYMENT',
  'MANUAL_DEDUCTIONS_OVER_HALF_WAGE',
  'OVERTIME_TWICE',
  'ADDED_DAYS_MAY_REPEAT',
  'ATTENDANCE_DIFFERENCE_NOT_PAID',
]);

type Warned = Pick<Payslip, 'warnings'>;

export const moneyWarnings = ({ warnings }: Warned): string[] => warnings.filter((code) => MONEY_WARNINGS.has(code));
