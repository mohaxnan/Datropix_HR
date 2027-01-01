import { cn } from '@/lib/utils';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { RunLoanSums } from './runPageModel';

/** The loans of a run beside its cost: they are in the net and not in the cost. Nothing without loans. */
export function LoansApart({ loans, className }: { loans: RunLoanSums; className?: string }) {
  const { t } = usePayrollTranslation();
  const sums = (['paidOut', 'takenBack'] as const).filter((key) => loans[key] !== 0);
  if (sums.length === 0) return null;
  return (
    <p data-loans-apart="" className={cn('flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground', className)}>
      <span>{t('runPage.figures.loans.title')}</span>
      {sums.map((key) => (
        <span key={key} data-loans={key}>
          {t(`runPage.figures.loans.${key}`)} <Sar halalas={loans[key]} unit />
        </span>
      ))}
    </p>
  );
}
