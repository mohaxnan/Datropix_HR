import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import { formatSar } from '@/modules/payroll/payrollModel';
import { freeInstallments, leftARun } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { EarlySettlement, Loan, LoanForgiving } from './loanTypes';
import type { FileResult } from './settlementFiles';
import { useLoansTranslation } from './useLoansTranslation';

/** What a saved change did, in words, from the loan before and after: on its own page and in the employee's file. */
export function useDoneText() {
  const { t } = useLoansTranslation();
  const { t: tFiles } = useAttachmentsTranslation();
  const monthLabel = useMonthLabel();
  return {
    /**
     * `problem`: the payment is recorded, and its file did not get there. `where`: the page shows the payments, or only his file does.
     * `changed`: recorded as it was sent first. That it was there already stands before anything about the file.
     */
    settled({ loan: next, settled_amount, repeated }: EarlySettlement, problem: FileResult | null, where: 'here' | 'inFile', changed = false): string {
      const already = repeated || changed ? [t('settle.already', { amount: formatSar(settled_amount), remaining: formatSar(next.outstanding) }), ...(changed ? [t('settle.changedNotSaved')] : [])].join(' ') : null;
      if (problem) {
        const why = { MAYBE: 'Maybe', LOST: 'Lost', HELD_BACK: 'Other' };
        const what = problem === 'MAYBE' || problem === 'LOST' || problem === 'HELD_BACK' ? t(`inFile.settlements.file${why[problem]}`) : t('inFile.settlements.fileFailed', { why: tFiles(`problem.${problem}`, { n: 10 }) });
        return [...(already ? [already] : []), what, t(`inFile.settlements.${problem === 'HELD_BACK' ? 'addOther' : problem === 'MAYBE' || where === 'inFile' ? 'addFile' : 'addLost'}${where === 'here' ? 'Here' : 'InFile'}`)].join(' ');
      }
      if (already) return already;
      if (next.stage === 'REPAID') return t('settle.done');
      if (next.in_payroll === next.outstanding) return t('settle.donePartial', { remaining: formatSar(next.in_payroll) });
      return t('settle.donePart', { amount: formatSar(settled_amount), remaining: formatSar(next.outstanding) });
    },
    /**
     * `held` = what payroll runs held before it. `found`: seen on the loan after an answer was lost, so it may be somebody else's (q1050-8);
     * `otherReason`: and its reason is not the one written now. `repeated` comes from the server, which knows the try by its key.
     */
    forgiven(held: readonly number[], { loan: next, forgiven_amount, left_in_payroll: left, repeated }: LoanForgiving, found: false | 'found' | 'otherReason'): string {
      return [
        t(found ? 'forgive.found' : repeated ? 'forgive.already' : next.stage === 'FORGIVEN' ? 'forgive.done' : 'forgive.donePart', { amount: formatSar(forgiven_amount) }),
        ...(found === 'otherReason' ? [t('forgive.foundReason')] : []),
        ...(left > 0 ? [t('forgive.left', { amount: formatSar(left) })] : []),
        ...(leftARun(held, next) ? [t('forgive.recalculate')] : []),
      ].join(' ');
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
