import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useKeptInTab } from '@/lib/thisTab';
import { RiyalText } from '@/modules/payroll/RiyalText';
import type { Loan } from './loanTypes';
import type { ForgiveAttempt } from './lostAnswer';
import { useDoneText } from './useDoneText';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * The dialog was closed without an answer, and the loan shows now that it was forgiven: said on the loan, with the run that is to be
 * calculated again (q1050-4). It stands until it is read, because the action may be gone with the rest of the loan.
 */
export function ForgivingFound({ loan, className }: { loan: Loan; className?: string }) {
  const { t } = useLoansTranslation();
  const doneText = useDoneText();
  const kept = useKeptInTab<ForgiveAttempt>(`loan-forgiving.${loan.id}`);
  const [, setRead] = useState(false);
  const attempt = kept.read();
  const amount = (loan.forgiven ?? 0) - (attempt?.before ?? 0);
  if (!attempt || amount <= 0) return null;
  return (
    <InlineMessage tone="warning" role="status" className={className}>
      <RiyalText>{doneText.forgiven(attempt.held, { loan, forgiven_amount: amount, left_in_payroll: loan.in_payroll, repeated: true }, false)}</RiyalText>{' '}
      <button
        type="button"
        className="underline underline-offset-4"
        onClick={() => {
          kept.drop();
          setRead(true);
        }}
      >
        {t('forgive.seen')}
      </button>
    </InlineMessage>
  );
}
