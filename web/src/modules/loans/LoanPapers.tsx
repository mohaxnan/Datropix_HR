import { useId } from 'react';
import { RecordPapers } from '@/components/attachments/RecordPapers';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { Loan } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/** The code loans registered for its papers: `loans::paper::PAPER_OWNER_TYPE`. */
export const LOAN_PAPER_OWNER_TYPE = 'loan_paper';

/**
 * The signed paper of a loan (T-0208). The employee and HR (who may request, pay out or change loans for him) open
 * and add it while the loan is open; only who manages loans removes one, never on his own loan. Nothing waits for it.
 */
export function LoanPapers({ loan, name, own, onClosed }: { loan: Loan; name: string; own: boolean; onClosed: () => void }) {
  const { t } = useLoansTranslation();
  const { can } = usePermissions();
  const id = useId();
  const staff = [PERMISSION.loansRequestOnBehalf, PERMISSION.loansDisburse, PERMISSION.loansManage].some(can);
  const open = loan.status === 'PENDING' || loan.status === 'ACTIVE';
  const mayOpen = own || staff;
  const some = (loan.file_count ?? 0) + (loan.unusable_file_count ?? 0) > 0;
  if (!some && !(mayOpen && open)) return null;
  const mayRemove = open && !own && can(PERMISSION.loansManage);
  return (
    <section aria-labelledby={id} className="mb-6 flex flex-col gap-2 rounded-card border border-border bg-card p-4">
      <h2 id={id} className="text-base font-semibold">
        {t('paper.title')}
      </h2>
      <p className="text-sm text-muted-foreground">{t(mayOpen ? (open ? 'paper.about' : 'paper.closed') : 'paper.noAccess')}</p>
      <RecordPapers
        ownerType={LOAN_PAPER_OWNER_TYPE}
        ownerId={loan.id}
        count={loan.file_count}
        unusable={loan.unusable_file_count}
        mayOpen={mayOpen}
        mayAdd={open}
        mayRemove={mayRemove}
        title={t('paper.of', { kind: t(`kind.${loan.kind}`), name })}
        description={`${t(own ? 'paper.audienceMine' : 'paper.audience')} ${t(!open ? 'paper.closed' : mayRemove ? 'paper.removes' : 'paper.addOnly')}`}
        field={t('paper.title')}
        onClosed={onClosed}
      />
    </section>
  );
}
