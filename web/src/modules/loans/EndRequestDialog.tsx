import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { ReasonField, Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { REASON_MAX, checkReason } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { Loan, LoanChangeRequest } from './loanTypes';
import { BalanceLines } from './SettleDialog';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

const TEXTS = { close: 'closeRequest', withdraw: 'withdraw' } as const;

/**
 * Ends an approved early payment that nobody paid: HR closes it and says why, or the employee withdraws
 * his own. Nothing is recorded as paid, so what is left and the deductions stay as they are.
 */
export function EndRequestDialog({
  loan,
  request,
  how,
  onClose,
  onEnded,
  onRefused,
}: {
  loan: Loan;
  request: LoanChangeRequest;
  how: keyof typeof TEXTS;
  onClose: () => void;
  onEnded: () => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave({ fields: ['reason'], onRefused });
  const text = TEXTS[how];
  const next = loan.next_installment;

  function submit() {
    const given = reason.trim();
    const wrong = how === 'close' ? checkReason(reason) : [...given].length > REASON_MAX ? 'form.tooLong' : null;
    if (wrong) {
      setErrors({ reason: wrong });
      return true;
    }
    return save(
      () => (how === 'close' ? loansApi.closeChange(client, loan.id, request.id, given) : loansApi.withdrawChange(client, loan.id, request.id, given || null)),
      onEnded,
    );
  }

  return (
    <FormDialog
      title={t(`${text}.title`)}
      description={t(`${text}.hint`)}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(errors.reason)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`${text}.confirm`)}
      dismissLabel={t('closeRequest.keep')}
    >
      <BalanceLines loan={loan} />
      <InlineMessage tone="info">
        {t('closeRequest.money')} {next ? t('closeRequest.next', { amount: formatSar(next.amount), month: monthLabel(next.due_month) }) : null}
      </InlineMessage>
      <ReasonField value={reason} error={errors.reason} required={how === 'close'} onChange={setReason} />
      <Refused text={refused} />
    </FormDialog>
  );
}
