import { useId, useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { ReasonField, Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { type PaymentValues, validateCorrection } from './loansModel';
import type { Loan } from './loanTypes';
import { PaymentFields } from './PaymentFields';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

type PayoutRecord = NonNullable<Loan['disbursement']>;

/** HR puts right the date, method or reference of a recorded payout. The first entry stays; no amount changes. */
export function CorrectPayoutDialog({
  loan,
  record,
  onClose,
  onSaved,
  onRefused,
}: {
  loan: Loan;
  /** The record as it is now; read again after a refusal. */
  record: PayoutRecord;
  onClose: () => void;
  onSaved: (loan: Loan) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<PaymentValues>(() => ({ paid_on: record.paid_on, method: record.method, reference: record.reference ?? '', note: '' }));
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave({ fields: ['paid_on', 'method', 'reference', 'reason'], onRefused });

  function submit() {
    const { errors: wrong, body } = validateCorrection(values, reason, record, today);
    if (!body) {
      setErrors(wrong);
      return true;
    }
    return save(() => loansApi.correctDisbursement(client, loan.id, body), onSaved);
  }

  return (
    <FormDialog
      title={t('correct.title')}
      description={t('correct.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('correct.confirm')}
    >
      <PaymentFields values={values} errors={errors} today={today} withNote={false} onChange={(key, value) => setValues((current) => ({ ...current, [key]: value }))} />
      <ReasonField value={reason} error={errors.reason} required onChange={setReason} />
      <Changes record={record} values={values} />
      <InlineMessage tone="info">{t('correct.money', { amount: formatSar(loan.principal) })}</InlineMessage>
      <Refused text={refused === 'refused.PAID_IN_RUN' ? 'refused.CORRECT_PAID_IN_RUN' : refused} />
    </FormDialog>
  );
}

/** Each field that will read differently: what it says now and what it will say. */
function Changes({ record, values }: { record: PayoutRecord; values: PaymentValues }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const headingId = useId();
  const reference = values.reference.trim() || null;
  const rows = [
    { label: t('payment.date'), from: dates.civil(record.paid_on), to: values.paid_on ? dates.civil(values.paid_on) : '—', changed: values.paid_on !== record.paid_on },
    { label: t('payment.method'), from: t(`method.${record.method}`), to: values.method ? t(`method.${values.method}`) : '—', changed: values.method !== record.method },
    { label: t('payment.reference'), from: record.reference ?? t('correct.noReference'), to: reference ?? t('correct.noReference'), changed: reference !== record.reference },
  ].filter((row) => row.changed);
  return (
    <section aria-labelledby={headingId} className="rounded-input border border-border p-3 text-sm">
      <h3 id={headingId} className="mb-2 font-medium">
        {t('correct.changes')}
      </h3>
      {rows.length === 0 ? (
        <p className="text-muted-foreground">{t('correct.noChange')}</p>
      ) : (
        <dl className="flex flex-col gap-2">
          {rows.map((row) => (
            <div key={row.label}>
              <dt className="text-muted-foreground">{row.label}</dt>
              <dd>
                {t('correct.now')} <bdi>{row.from}</bdi>
              </dd>
              <dd className="font-medium">
                {t('correct.after')} <bdi>{row.to}</bdi>
              </dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}
