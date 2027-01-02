import { useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { eosApi } from '../eosApi';
import type { Settlement, SettlementPayment } from '../eosTypes';
import { Money } from '../eosUi';
import { ranMeanwhile } from '../salary/salaryModel';
import { useEosTranslation } from '../useEosTranslation';
import { EMPTY_PAYMENT, PAYMENT_METHODS, type PaymentValues, TEXT_MAX, reasonProblem, seePayment, seeReversal, validatePayment } from './paymentModel';
import { type Doubt, useSettlementSave } from './useSettlementSave';

interface DialogProps {
  settlement: Settlement;
  /** `inDoubt`: it is not known whether the last try was recorded, so what stands behind must be read again. */
  onClose: (inDoubt: boolean) => void;
  onRead: (now: Settlement) => void;
  onDone: (now: Settlement, same: boolean) => void;
}

/** Records that the net amount of a confirmed settlement was paid. No money moves here. */
export function RecordPaymentDialog({ settlement: s, name, onClose, onRead, onDone }: DialogProps & { name: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const maySettings = usePermissions().can(PERMISSION.settingsUpdate);
  const [before] = useState((s.payment_reversals ?? []).length);
  const [values, setValues] = useState<PaymentValues>(EMPTY_PAYMENT);
  const { saving, errors, setErrors, refused, failure, doubt, inDoubt, save } = useSettlementSave({
    settlement: s,
    fields: ['paid_on', 'method', 'reference', 'method_reason', 'payee_note'] as const,
    onRead,
    onDone,
  });
  const set = (change: Partial<PaymentValues>) => setValues((current) => ({ ...current, ...change }));
  const err = (key: keyof PaymentValues) => (errors[key] ? t(errors[key]) : undefined);
  const cash = values.method === 'CASH';
  const methods = s.payment_methods ?? PAYMENT_METHODS;

  function submit() {
    const checked = validatePayment(values, today);
    const body = checked.body;
    if (!body) {
      setErrors(checked.errors);
      return true;
    }
    return save((key) => eosApi.recordPayment(client, s.id, { ...body, idempotency_key: key }), (now) => seePayment(now, body, before));
  }

  return (
    <FormDialog
      title={t('payment.record.title')}
      description={
        <>
          {t('payment.record.hint', { name })} <Money halalas={s.net_amount} unit />
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(inDoubt)}
      onSubmit={submit}
      submitDisabled={refused !== null || doubt === 'takenBack'}
      submitLabel={t(doubt === 'unknown' ? 'payment.doubt.record.look' : 'payment.record.save')}
    >
      {ranMeanwhile(s) ? <InlineMessage tone="warning">{t('salary.runClosedPay')}</InlineMessage> : null}
      <DoubtNote of={doubt} what="record" />
      <fieldset disabled={doubt === 'unknown' || saving} className="contents">
        <Field label={t('payment.paidOn')} required error={err('paid_on')}>
          {(control) => <Input {...control} type="date" name="paid_on" max={today} value={values.paid_on} onChange={(event) => set({ paid_on: event.target.value })} />}
        </Field>
        {values.paid_on && values.paid_on < s.last_working_day ? (
          <InlineMessage tone="warning" role="status">
            {t('payment.beforeLastDay', { date: dates.civil(s.last_working_day) })}
          </InlineMessage>
        ) : null}
        <Field label={t('payment.methodLabel')} hint={cash ? t('payment.cashHint') : methods.includes('CASH') ? undefined : t('payment.cashNotOffered')} required error={err('method')}>
          {(control) => (
            <Select {...control} name="method" value={values.method} onChange={(event) => set({ method: event.target.value as PaymentValues['method'] })}>
              <option value="">{t('payment.pickMethod')}</option>
              {methods.map((method) => (
                <option key={method} value={method}>
                  {t(`payment.method.${method}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {(errors.method === 'payment.error.CASH_NOT_EXEMPT' || !methods.includes('CASH')) && maySettings ? (
          <p className="text-sm">
            <Link href="/admin/settings/payroll?focus=payroll.cash_exemption_reference" className="underline underline-offset-4">
              {t('payment.toExemption')}
            </Link>
          </p>
        ) : null}
        {cash ? (
          <Field label={t('payment.why')} hint={t('payment.whyHint')} required error={err('method_reason')}>
            {(control) => <Input {...control} name="method_reason" value={values.method_reason} onChange={(event) => set({ method_reason: event.target.value })} />}
          </Field>
        ) : null}
        <Field label={t('payment.reference')} hint={t(cash ? 'payment.referenceHintCash' : 'payment.referenceHint')} required={values.method === 'BANK_TRANSFER'} error={err('reference')}>
          {(control) => <Input {...control} name="reference" dir="ltr" value={values.reference} onChange={(event) => set({ reference: event.target.value })} />}
        </Field>
        <Field label={t('payment.note')} hint={t('payment.noteHint', { max: TEXT_MAX })} error={err('payee_note')}>
          {(control) => <Input {...control} name="payee_note" value={values.payee_note} onChange={(event) => set({ payee_note: event.target.value })} />}
        </Field>
      </fieldset>
      <InlineMessage tone="info">{t('payment.recordOnly')}</InlineMessage>
      <Refused text={refused} />
    </FormDialog>
  );
}

/** Takes back a payment record that was wrong: it stays visible with the reason, and no money moves. */
export function ReversePaymentDialog({ settlement: s, payment, onClose, onRead, onDone }: DialogProps & { payment: SettlementPayment }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  // The record the reader saw as wrong: a later one is never taken back by this dialog.
  const [wrong] = useState(payment);
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, doubt, inDoubt, save } = useSettlementSave({ settlement: s, fields: ['reason'] as const, onRead, onDone });

  function submit() {
    const problem = reasonProblem(reason);
    if (problem) {
      setErrors({ reason: problem });
      return true;
    }
    const text = reason.trim();
    return save((key) => eosApi.reversePayment(client, s.id, { payment_id: wrong.id, reason: text, idempotency_key: key }), (now) => seeReversal(now, wrong.id, text));
  }

  return (
    <FormDialog
      title={t('payment.reverse.title')}
      description={
        <>
          {t('payment.reverse.text')}
          {/* Only the settlement of an exit case has a last day to pay. */}
          {s.due_by ? ` ${t('payment.reverse.reopens')}` : null}
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(inDoubt)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={t(doubt === 'unknown' ? 'payment.doubt.reverse.look' : 'payment.reverse.save')}
      submitVariant={doubt === 'unknown' ? 'default' : 'destructive'}
      dismissLabel={t('payment.reverse.keep')}
    >
      <DoubtNote of={doubt} what="reverse" />
      <p className="text-sm">
        <Money halalas={wrong.amount} unit /> · {t(`payment.method.${wrong.method}`)} · {dates.civil(wrong.paid_on)}
      </p>
      <Field label={t('payment.reverse.reason')} hint={t('payment.reverse.hint')} required error={errors.reason ? t(errors.reason) : undefined}>
        {(control) => <Input {...control} name="reason" disabled={doubt === 'unknown' || saving} value={reason} onChange={(event) => setReason(event.target.value)} />}
      </Field>
      <Refused text={refused} />
    </FormDialog>
  );
}

function DoubtNote({ of: doubt, what }: { of: Doubt | null; what: 'record' | 'reverse' }) {
  const { t } = useEosTranslation();
  return doubt ? (
    <InlineMessage tone="warning" role="alert">
      {t(`payment.doubt.${what}.${doubt}`)}
    </InlineMessage>
  ) : null;
}

function Refused({ text }: { text: string | null }) {
  const { t } = useEosTranslation();
  return text ? (
    <InlineMessage tone="danger" role="alert">
      {t(text)}
    </InlineMessage>
  ) : null;
}
