import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { formatSar } from '@/modules/payroll/payrollModel';
import { percentOf } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { Loan } from './loanTypes';
import { LOANS_PATHS } from './paths';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

/** My loans that wait for my yes or no to the deduction, each with the way to its question (T-0228). Nothing when none does. */
export function ConsentWaiting({ loans }: { loans: readonly Loan[] }) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const waiting = loans.flatMap((loan) => (loan.consent_check?.state === 'MISSING' ? [{ loan, check: loan.consent_check }] : []));
  if (waiting.length === 0) return null;
  return (
    <section aria-labelledby="loan-questions" className="mb-4 flex flex-col gap-3 rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
      <h2 id="loan-questions" className="text-base font-semibold">
        {t('consent.waiting.title')}
      </h2>
      <ul className="flex flex-col gap-3">
        {waiting.map(({ loan, check }) => {
          const name = t('consent.waiting.loan', { kind: typeName(loan), amount: formatSar(loan.principal) });
          return (
            <li key={loan.id} className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
              <div className="flex min-w-0 flex-col gap-0.5">
                <p className="font-medium">{name}</p>
                {/* His own loans: the server always sends him the sum. */}
                {check.together === null ? null : (
                  <p>{t('consent.waiting.takes', { amount: formatSar(check.together), month: monthLabel(check.month), share: percentOf(check.share_bp) })}</p>
                )}
              </div>
              <Button asChild variant="outline" className="shrink-0 max-sm:h-11">
                <Link href={LOANS_PATHS.consent(loan.id)}>
                  {t('consent.toAnswer')} <span className="sr-only">({name})</span>
                </Link>
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
