import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PaymentDialogProps, People, Refusals, useTitle, usePaymentSave } from './PaymentDialogs';
import { MAX_PAYMENTS, earliestSheet, may, reasonProblem, receiptBody, receiptProblem, sumOf, undoBody } from './paymentsModel';

/**
 * The sheet these people signed on one day: their money arrived (T-0150 slice 2). Whoever said that nothing arrived
 * needs a sheet signed on that day or later, and he can still say it again.
 */
export function RecordReceiptDialog({ run, items, nameOf, onClose, onSaved, onReread }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const month = useMonthLabel()(run.month);
  const title = useTitle('receipt', items, nameOf, month);
  const [signedOn, setSignedOn] = useState(today);
  const [error, setError] = useState<string | undefined>();
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  const waiting = items.filter((item) => may(item, 'RECORD_RECEIPT'));
  const tooMany = waiting.length > MAX_PAYMENTS;
  const earliest = earliestSheet(waiting);
  const denied = waiting.filter((item) => item.status === 'NOT_RECEIVED');

  async function submit() {
    if (waiting.length === 0 || tooMany) return false;
    const problem = receiptProblem(signedOn, waiting, today);
    setError(problem);
    if (problem) return true;
    const key = save.keyFor({ signedOn, waiting: waiting.map((item) => [item.payslip_id, item.version]) });
    const outcome = await save.save(waiting, () => payrollApi.recordReceipt(client, run.id, receiptBody(waiting, signedOn, key)));
    const wrong = outcome?.ok === false ? outcome.failure.details.find(({ field }) => field === 'received_on') : undefined;
    if (wrong) setError(wrong.code === 'FUTURE_DATE' ? 'payments.error.SHEET_FUTURE' : 'form.date');
    return !!wrong;
  }

  return (
    <FormDialog
      title={title}
      description={
        <>
          {t('hs.count', { count: waiting.length })} · <Sar halalas={sumOf(waiting)} unit />
        </>
      }
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('payments.receipt.save')}
      hideSubmit={waiting.length === 0 || tooMany}
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t('payments.receipt.text')}</p>
      {denied.length > 0 ? (
        <InlineMessage tone="warning">
          <p>{t('payments.receipt.denied')}</p>
          <ul className="list-disc ps-5">
            {denied.map((item) => (
              <li key={item.payslip_id}>{nameOf(item)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      <People items={waiting} nameOf={nameOf} />
      <Field
        label={t('payments.receipt.date')}
        hint={earliest ? t('payments.receipt.dateHint', { date: dates.civil(earliest) }) : undefined}
        required
        error={error ? t(error) : undefined}
      >
        {(control) => (
          <Input
            {...control}
            type="date"
            max={today}
            min={earliest ?? undefined}
            value={signedOn}
            onChange={({ target }) => {
              setSignedOn(target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}

/** A sheet recorded by mistake: each payment is again what it was, also "says: not received". */
export function UndoReceiptDialog({ run, items, nameOf, onClose, onSaved, onReread }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(run.month);
  const title = useTitle('receiptUndo', items, nameOf, month);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  const undoable = items.filter((item) => may(item, 'UNDO_RECEIPT'));
  const tooMany = undoable.length > MAX_PAYMENTS;

  async function submit() {
    if (undoable.length === 0 || tooMany) return false;
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem) return true;
    const key = save.keyFor({ reason, undoable: undoable.map((item) => [item.payslip_id, item.version]) });
    const outcome = await save.save(undoable, () => payrollApi.undoReceipt(client, run.id, undoBody(undoable, reason, key)));
    return outcome?.ok === false && outcome.failure.details.some(({ field }) => field === 'reason');
  }

  return (
    <FormDialog
      title={title}
      description={t('hs.count', { count: undoable.length })}
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('payments.receiptUndo.save')}
      submitVariant="destructive"
      hideSubmit={undoable.length === 0 || tooMany}
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t('payments.receiptUndo.text')}</p>
      <People items={undoable} nameOf={nameOf} />
      <Field label={t('payments.undo.reason')} hint={t('payments.undo.hint')} required error={error ? t(error) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={reason}
            onChange={({ target }) => {
              setReason(target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
