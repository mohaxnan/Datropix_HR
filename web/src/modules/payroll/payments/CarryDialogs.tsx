import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import { Sar } from '../payrollUi';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PaymentDialogProps, People, Refusals, usePaymentSave, useTitle } from './PaymentDialogs';
import { MAX_PAYMENTS, nextSalaryOf, reasonProblem, sumOf, undoBody } from './paymentsModel';

/** The later salary of the same legal entity, as far as the list of runs tells it now (spec 16 §6.3). */
function useNextSalary(run: PaymentDialogProps['run']) {
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.listRuns(client, { legal_entity_id: run.legal_entity_id, limit: PAYROLL_MAX_PAGE }), [client, run.legal_entity_id]);
  return state.status === 'ready' ? nextSalaryOf(state.data.items, run) : null;
}

/**
 * "Pay with the next salary" (spec 16 §9.6): paying later means paying late, so paying now comes first. The amount
 * stands beside the later net and is in none of its totals.
 */
export function CarryDialog({ run, items, nameOf, onClose, onSaved, onReread, onSwitch }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const month = monthLabel(items[0]?.month ?? run.month);
  const title = useTitle('carry', items, nameOf, month);
  const next = useNextSalary(run);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  const carriable = items.filter((item) => item.allowed_actions.includes('CARRY'));
  const tooMany = carriable.length > MAX_PAYMENTS;
  const closed = next?.kind === 'closed';
  const later = next?.kind === 'open' ? monthLabel(next.month) : null;
  const amount = formatSar(sumOf(carriable));
  const payNow = onSwitch && carriable.some((item) => item.allowed_actions.includes('RECORD'));

  async function submit() {
    if (carriable.length === 0 || tooMany) return false;
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem) return true;
    const key = save.keyFor({ carry: reason, carriable: carriable.map((item) => [item.payslip_id, item.version]) });
    const outcome = await save.save(carriable, () => payrollApi.carrySalaries(client, run.id, undoBody(carriable, reason, key)));
    return outcome?.ok === false && outcome.failure.details.some(({ field }) => field === 'reason');
  }

  return (
    <FormDialog
      title={title}
      description={
        <>
          {t('hs.count', { count: carriable.length })} · <Sar halalas={sumOf(carriable)} unit />
        </>
      }
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={later ? t('payments.carry.later', { next: later }) : t('payments.carry.laterAny')}
      hideSubmit={carriable.length === 0 || tooMany || closed}
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <InlineMessage tone="warning">{t('payments.carry.warn', { month })}</InlineMessage>
      {payNow ? (
        <Button type="button" className="self-start max-md:h-11 max-md:w-full" onClick={() => onSwitch('record')}>
          {t('payments.carry.now')}
        </Button>
      ) : null}
      {closed ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.NO_OPEN_RUN')}
        </InlineMessage>
      ) : (
        <p className="text-sm">
          <RiyalText>{later ? t('payments.carry.text', { amount, next: later }) : t(next?.kind === 'none' ? 'payments.carry.textWait' : 'payments.carry.textAny', { amount })}</RiyalText>
        </p>
      )}
      <People items={carriable} nameOf={nameOf} />
      {closed ? null : (
        <Field label={t('payments.carry.reason')} hint={t('payments.undo.hint')} required error={error ? t(error) : undefined}>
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
      )}
    </FormDialog>
  );
}

/** Not with the later salary after all: due in its own month again. Only while that run is not sent. */
export function UndoCarryDialog({ run, items, nameOf, onClose, onSaved, onReread }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(items[0]?.month ?? run.month);
  const title = useTitle('carryUndo', items, nameOf, month);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  const undoable = items.filter((item) => item.allowed_actions.includes('UNDO_CARRY'));
  const tooMany = undoable.length > MAX_PAYMENTS;

  async function submit() {
    if (undoable.length === 0 || tooMany) return false;
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem) return true;
    const key = save.keyFor({ uncarry: reason, undoable: undoable.map((item) => [item.payslip_id, item.version]) });
    const outcome = await save.save(undoable, () => payrollApi.undoCarry(client, run.id, undoBody(undoable, reason, key)));
    return outcome?.ok === false && outcome.failure.details.some(({ field }) => field === 'reason');
  }

  return (
    <FormDialog
      title={title}
      description={
        <>
          {t('hs.count', { count: undoable.length })} · <Sar halalas={sumOf(undoable)} unit />
        </>
      }
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('payments.carryUndo.save')}
      hideSubmit={undoable.length === 0 || tooMany}
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t('payments.carryUndo.text', { month })}</p>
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
