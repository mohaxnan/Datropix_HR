import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { Refused } from './ChangeFields';
import type { Loan } from './loanTypes';
import { EMPTY_PAYMENT, type PaymentValues, validatePayment, CONSENT_MISSING } from './loansModel';
import { goToPapers } from './LoanConsent';
import { loansApi } from './loansApi';
import { Money } from './loansUi';
import { PaymentFields } from './PaymentFields';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/** Records that an approved loan was paid to the employee. No money moves here, and it is written once. */
export function PayoutDialog({
  loan,
  name,
  onClose,
  onSaved,
  onRefused,
}: {
  loan: Loan;
  /** The employee who received the payment. */
  name: string;
  onClose: () => void;
  onSaved: (loan: Loan) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<PaymentValues>(EMPTY_PAYMENT);
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave({ fields: ['paid_on', 'method', 'reference', 'note'], onRefused });

  function submit() {
    const checked = validatePayment(values, today);
    if (!checked.body) {
      setErrors(checked.errors);
      return true;
    }
    const body = checked.body;
    return save(() => loansApi.disburse(client, loan.id, body), onSaved);
  }

  return (
    <FormDialog
      title={t('payout.title')}
      description={
        <>
          {t('payout.hint', { name })} <Money halalas={loan.principal} unit />
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('payout.confirm')}
    >
      <PaymentFields values={values} errors={errors} today={today} onChange={(key, value) => setValues((current) => ({ ...current, [key]: value }))} />
      <InlineMessage tone="info">{t('payout.recordOnly')}</InlineMessage>
      <Refused
        text={refused}
        onPapers={() => {
          onClose();
          goToPapers();
        }}
      />
      {refused === CONSENT_MISSING ? <p className="text-sm">{t('payout.askHim')}</p> : null}
    </FormDialog>
  );
}
