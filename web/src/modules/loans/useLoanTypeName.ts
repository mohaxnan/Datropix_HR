import { usePick } from '@/modules/approvals/approvalsUi';
import type { LoanKind, LoanTypeRef } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/** What the company calls the type of a loan, in the language of the page; without an answer about it, the rule it follows. */
export function useLoanTypeName() {
  const { t } = useLoansTranslation();
  const pick = usePick();
  return ({ loan_type: type, kind }: { loan_type?: LoanTypeRef | null; kind: LoanKind }): string => (type ? pick(type.name_ar, type.name_en) : t(`kind.${kind}`));
}
