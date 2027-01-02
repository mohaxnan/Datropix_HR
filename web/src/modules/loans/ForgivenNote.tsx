import { InlineMessage } from '@/components/ui/field';
import { formatSar } from '@/modules/payroll/payrollModel';
import { freeInstallments } from './loansModel';
import type { Loan } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/** The rest was forgiven and something is still owed: a payroll run held it then (T-0279 S4). */
export function ForgivenNote({ loan, own, className }: { loan: Loan; own: boolean; className?: string }) {
  const { t } = useLoansTranslation();
  const open = loan.open_after_forgiving;
  if (!open) return null;
  const free = freeInstallments(loan).length > 0;
  const text = t(free ? 'forgiven.openFree' : 'forgiven.openHeld', { amount: formatSar(loan.forgiven ?? 0), open: formatSar(open) });
  return (
    <InlineMessage tone="info" className={className}>
      {free && !own ? `${text} ${t('forgiven.again')}` : text}
    </InlineMessage>
  );
}
