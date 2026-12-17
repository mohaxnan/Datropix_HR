import { CircleAlertIcon } from 'lucide-react';
import type { Payslip } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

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
export const generalWarnings = ({ warnings }: Warned): string[] => warnings.filter((code) => !MONEY_WARNINGS.has(code));

/** In the employee's row: each one in words, apart from the count of the general ones. */
export function MoneyWarnings({ payslip }: { payslip: Warned }) {
  const { t } = usePayrollTranslation();
  return moneyWarnings(payslip).map((code) => (
    <span key={code} className="flex items-start gap-1 text-xs font-semibold text-danger-fg">
      <CircleAlertIcon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      {t(`money.short.${code}`)}
    </span>
  ));
}
