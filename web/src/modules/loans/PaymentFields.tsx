import { Field, Input, Select } from '@/components/ui/field';
import type { PayoutMethod } from './loanTypes';
import { PAYMENT_NOTE_MAX, PAYOUT_METHODS, type PaymentErrors, type PaymentValues } from './loansModel';
import { useLoansTranslation } from './useLoansTranslation';

/** Date, method, reference and note of a payment that was made outside the system. */
export function PaymentFields({
  values,
  errors,
  today,
  withNote = true,
  noteHint,
  onChange,
}: {
  values: PaymentValues;
  errors: PaymentErrors;
  today: string;
  withNote?: boolean;
  /** After how long it may be: who reads it. */
  noteHint?: string;
  onChange: (key: keyof PaymentValues, value: string) => void;
}) {
  const { t } = useLoansTranslation();
  const err = (key: keyof PaymentValues) => (errors[key] ? t(errors[key]) : undefined);
  return (
    <>
      <Field label={t('payment.date')} required error={err('paid_on')}>
        {(control) => <Input {...control} type="date" name="paid_on" max={today} value={values.paid_on} onChange={(event) => onChange('paid_on', event.target.value)} />}
      </Field>
      <Field label={t('payment.method')} required error={err('method')}>
        {(control) => (
          <Select {...control} name="method" value={values.method} onChange={(event) => onChange('method', event.target.value as PayoutMethod)}>
            <option value="">{t('payment.pickMethod')}</option>
            {PAYOUT_METHODS.map((method) => (
              <option key={method} value={method}>
                {t(`method.${method}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('payment.reference')} hint={t('payment.referenceHint')} required={values.method === 'BANK_TRANSFER'} error={err('reference')}>
        {(control) => <Input {...control} name="reference" dir="ltr" value={values.reference} onChange={(event) => onChange('reference', event.target.value)} />}
      </Field>
      {withNote ? (
        <Field label={t('payment.note')} hint={[t('payment.noteHint', { max: PAYMENT_NOTE_MAX }), noteHint].filter(Boolean).join(' ')} error={err('note')}>
          {(control) => <Input {...control} name="note" value={values.note} onChange={(event) => onChange('note', event.target.value)} />}
        </Field>
      ) : null}
    </>
  );
}
