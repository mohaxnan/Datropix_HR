import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { EMPTY_PAYMENT, type PaymentValues, type SettleValues, closedFor, validatePayment, validateSettle } from './loansModel';
import { Money } from './loansUi';
import type { LoadState } from '@/lib/apiResult';
import type { EarlySettlement, Loan, LoanChangeRequest } from './loanTypes';
import { PaymentFields } from './PaymentFields';
import { SettleFields } from './SettleFields';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * HR records what the employee paid early, outside payroll. With `answers`, an approved request of the
 * employee: its amount is filled in and the payment closes the request. Without one, nothing is sent
 * until the requests are read (they are read again after a refusal).
 */
export function SettleDialog({
  loan,
  answers,
  requests,
  onReadRequests,
  onClose,
  onSettled,
  onRefused,
}: {
  loan: Loan;
  answers: LoanChangeRequest | null;
  requests: LoadState<unknown>['status'];
  onReadRequests: () => void;
  onClose: () => void;
  onSettled: (result: EarlySettlement) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [amounts, setAmounts] = useState<SettleValues>(() => ({
    part: answers?.amount ? 'part' : 'all',
    amount: answers?.amount ? sarInputValue(answers.amount) : '',
    effect: answers?.effect ?? 'FEWER_INSTALLMENTS',
  }));
  const [payment, setPayment] = useState<PaymentValues>(EMPTY_PAYMENT);
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave({ fields: ['amount', 'paid_on', 'method', 'reference', 'note'], onRefused });

  const reading = !answers && requests === 'loading';
  const unread = !answers && requests === 'failed';

  function submit() {
    if (unread) {
      onReadRequests();
      return false;
    }
    const what = validateSettle(amounts);
    const paid = validatePayment(payment, today);
    if (!what.body || !paid.body) {
      setErrors({ ...what.errors, ...paid.errors });
      return true;
    }
    const body = { ...what.body, ...paid.body, schedule_version: loan.schedule_version, change_request_id: answers?.id ?? null };
    return save(() => loansApi.settle(client, loan.id, body), onSettled);
  }

  return (
    <FormDialog
      title={t('settle.title')}
      description={t(amounts.part === 'all' ? 'settle.hint' : 'settle.hintPart')}
      saving={saving || reading}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(unread ? 'settle.readAgain' : 'settle.confirm')}
    >
      {answers ? <InlineMessage tone="info">{t('settle.answers', { date: dates.instant(answers.created_at) })}</InlineMessage> : null}
      <BalanceLines loan={loan} />
      <SettleFields values={amounts} error={errors.amount} onChange={(change) => setAmounts((current) => ({ ...current, ...change }))} />
      <PaymentFields values={payment} errors={errors} today={today} onChange={(key, value) => setPayment((current) => ({ ...current, [key]: value }))} />
      <p className="text-sm text-muted-foreground">{t('settle.outside')}</p>
      <Refused text={closedFor(refused, 'SETTLE')} />
      {reading ? <InlineMessage tone="info">{t('settle.reading')}</InlineMessage> : null}
      {unread ? (
        <InlineMessage tone="danger" role="alert">
          {t('settle.unread')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

/** What is left, and the part of it that a calculated run already holds: both as the server gives them. */
export function BalanceLines({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  return (
    <dl className="flex flex-col gap-1 text-sm">
      <div className="flex justify-between gap-4">
        <dt className="text-muted-foreground">{t('detail.outstanding')}</dt>
        <dd className="font-medium"><Money halalas={loan.outstanding} unit /></dd>
      </div>
      {loan.in_payroll > 0 ? (
        <div className="flex justify-between gap-4">
          <dt className="text-muted-foreground">{t('detail.inPayroll')}</dt>
          <dd className="font-medium"><Money halalas={loan.in_payroll} unit /></dd>
        </div>
      ) : null}
    </dl>
  );
}
