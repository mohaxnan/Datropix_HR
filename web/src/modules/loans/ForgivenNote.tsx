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
  // Of several runs one may have let its installments go, and another not (q1050-3).
  const free = freeInstallments(loan).reduce((sum, { amount }) => sum + amount, 0);
  const held = open - free;
  const text = t(free <= 0 ? 'forgiven.openHeld' : held > 0 ? 'forgiven.openBoth' : 'forgiven.openFree', { amount: formatSar(loan.forgiven ?? 0), open: formatSar(open), held: formatSar(held), free: formatSar(free) });
  return (
    <InlineMessage tone="info" className={className}>
      {free > 0 && !own ? `${text} ${t(held > 0 ? 'forgiven.againPart' : 'forgiven.again', { free: formatSar(free) })}` : text}
    </InlineMessage>
  );
}
