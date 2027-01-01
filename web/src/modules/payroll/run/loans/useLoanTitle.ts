import type { Loan } from '@/modules/loans/loanTypes';
import { scheduleStart } from '@/modules/loans/loansModel';
import { useLoanTypeName } from '@/modules/loans/useLoanTypeName';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar } from '../../payrollModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** The type of a loan; beside another of the same name also its amount, and its first month when that is the same too. */
export function useLoanTitle(loans: readonly Loan[]) {
  const { t } = usePayrollTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  return (loan: Loan): string => {
    const kind = typeName(loan);
    const alike = loans.filter((other) => other.id !== loan.id && typeName(other) === kind);
    if (alike.length === 0) return kind;
    const title = t('runLoans.titleAmount', { kind, amount: formatSar(loan.principal) });
    return alike.some((other) => other.principal === loan.principal) ? t('runLoans.titleMonth', { title, month: monthLabel(scheduleStart(loan)) }) : title;
  };
}
