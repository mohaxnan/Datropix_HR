import type { Loan } from '@/modules/loans/loanTypes';
import { useLoansTranslation } from '@/modules/loans/useLoansTranslation';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar } from '../../payrollModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** The kind of a loan; beside another of the same kind also its amount, and its first month when that is the same too. */
export function useLoanTitle(loans: readonly Loan[]) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  return (loan: Loan): string => {
    const kind = tLoans(`kind.${loan.kind}`);
    const alike = loans.filter((other) => other.id !== loan.id && other.kind === loan.kind);
    if (alike.length === 0) return kind;
    const title = t('runLoans.titleAmount', { kind, amount: formatSar(loan.principal) });
    return alike.some((other) => other.principal === loan.principal) ? t('runLoans.titleMonth', { title, month: monthLabel(loan.first_month) }) : title;
  };
}
