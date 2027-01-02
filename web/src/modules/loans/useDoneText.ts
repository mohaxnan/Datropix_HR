import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import { formatSar } from '@/modules/payroll/payrollModel';
import { freeInstallments } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { EarlySettlement, Loan } from './loanTypes';
import type { FileResult } from './settlementFiles';
import { useLoansTranslation } from './useLoansTranslation';

/** What a saved change did, in words, from the loan before and after: on its own page and in the employee's file. */
export function useDoneText() {
  const { t } = useLoansTranslation();
  const { t: tFiles } = useAttachmentsTranslation();
  const monthLabel = useMonthLabel();
  return {
    /** `problem`: the payment is recorded, and its file did not get there. `where`: the page shows the payments, or only his file does. */
    settled({ loan: next, settled_amount, repeated }: EarlySettlement, problem: FileResult | null, where: 'here' | 'inFile'): string {
      if (problem) {
        const what = problem === 'MAYBE' || problem === 'LOST' ? t(`inFile.settlements.file${problem === 'LOST' ? 'Lost' : 'Maybe'}`) : t('inFile.settlements.fileFailed', { why: tFiles(`problem.${problem}`, { n: 10 }) });
        return `${what} ${t(`inFile.settlements.addFile${where === 'here' ? 'Here' : 'InFile'}`)}`;
      }
      if (repeated) return t('settle.already', { amount: formatSar(settled_amount), remaining: formatSar(next.outstanding) });
      if (next.stage === 'REPAID') return t('settle.done');
      if (next.in_payroll === next.outstanding) return t('settle.donePartial', { remaining: formatSar(next.in_payroll) });
      return t('settle.donePart', { amount: formatSar(settled_amount), remaining: formatSar(next.outstanding) });
    },
    paidOut(loan: Loan, next: Loan): string {
      const before = freeInstallments(loan)[0]?.due_month;
      const first = freeInstallments(next)[0]?.due_month;
      return before && first && before !== first ? t('payout.doneMoved', { from: monthLabel(before), to: monthLabel(first) }) : t('payout.done');
    },
    wayChanged(loan: Loan, next: Loan): string {
      if (next.payout_way === loan.payout_way) return t(next.payout_due_on ? 'payout.dueDone' : 'payout.dueNone');
      if (next.stage === 'AWAITING_APPROVAL' && next.payout_way) return t(`payout.way.doneOnApproval.${next.payout_way}`);
      const left = loan.payout_run_id && !next.payout_run_id && next.payout_way === 'OUTSIDE';
      return t(left ? 'payout.way.doneLeft' : `payout.way.done${next.payout_way}`);
    },
  };
}
