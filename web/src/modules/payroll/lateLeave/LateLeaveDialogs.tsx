import { useState } from 'react';
import { Field, InlineMessage, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { type LateLeave, type Moved, REASON, movedOf, sameRow } from './lateLeaveModel';

interface AnswerProps {
  item: LateLeave;
  onClose: () => void;
  onDone: (text: string) => void;
  /** It is not any more what was read. */
  onMoved: (why: Moved) => void;
}

/** Leaves the salary as it was paid, with a reason, for exactly the days and the amount that were read. */
export function LeaveDialog({ item, onClose, onDone, onMoved }: AnswerProps) {
  const { t } = usePayrollTranslation();
  const { t: late } = usePayrunTranslation();
  const client = useApiClient();
  const words = useWords(item);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  /** No answer came: it was stored when the row is left now with this very reason. */
  async function arrived(text: string): Promise<boolean> {
    const now = await callApi(() => payrollApi.lateUnpaidLeave(client, { state: 'LEFT', month: item.month, employee_id: item.employee.id }));
    return now.ok && now.data.items.some((one) => sameRow(one, item) && one.check === item.check && one.left?.reason === text);
  }

  async function submit(): Promise<boolean> {
    const text = reason.trim();
    const length = [...text].length;
    const wrong = length < REASON.min || length > REASON.max ? t('moveDiff.reasonLength', REASON) : undefined;
    setError(wrong);
    if (wrong) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.leaveLateUnpaidLeave(client, item.run_id, item.employee.id, { reason: text, check: item.check }));
    const stored = outcome.ok || ((isUnsure(outcome.failure) || movedOf(outcome.failure) === 'already') && (await arrived(text)));
    setSaving(false);
    if (stored) onDone(late('lateLeave.leave.done', words));
    else if (!outcome.ok) {
      const why = movedOf(outcome.failure);
      if (why) onMoved(why);
      else setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog title={late('lateLeave.leave.title', words)} description={late('lateLeave.leave.about')} saving={saving} failure={failure} hasErrors={!!error} onClose={onClose} onSubmit={submit} submitLabel={late('lateLeave.leave.submit')}>
      <WhatStays item={item} />
      <Field label={late('lateLeave.reason')} required hint={late('lateLeave.leave.hint', REASON)} error={error}>
        {(control) => (
          <textarea
            {...control}
            rows={3}
            className={cn(controlClasses, 'h-auto py-2 leading-relaxed')}
            maxLength={REASON.max * 2}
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

/** Takes that back: the row waits for an answer again. */
export function TakeBackDialog({ item, onClose, onDone, onMoved }: AnswerProps) {
  const { t: late } = usePayrunTranslation();
  const client = useApiClient();
  const words = useWords(item);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.takeBackLateUnpaidLeave(client, item.run_id, item.employee.id));
    setSaving(false);
    if (outcome.ok) onDone(late('lateLeave.back.done', words));
    else {
      // Also when the first answer was lost: nobody left it any more, which the list shows.
      const why = movedOf(outcome.failure);
      if (why) onMoved(why);
      else setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog title={late('lateLeave.back.title', words)} description={late('lateLeave.back.about')} saving={saving} failure={failure} hasErrors={false} onClose={onClose} onSubmit={submit} submitLabel={late('lateLeave.back.submit')}>
      <WhatStays item={item} />
    </FormDialog>
  );
}

function useWords(item: LateLeave) {
  const pick = usePick();
  const monthLabel = useMonthLabel();
  return { name: pick(item.employee.full_name_ar, item.employee.full_name_en), month: monthLabel(item.month) };
}

/** What nobody pays or takes while the row is left. */
function WhatStays({ item: { amount } }: { item: LateLeave }) {
  const { t: late } = usePayrunTranslation();
  return (
    <InlineMessage>
      {amount === null ? (
        late('lateLeave.noAmount')
      ) : amount === 0 ? (
        late('lateLeave.stays.nothing')
      ) : (
        <>
          {late(amount > 0 ? 'lateLeave.stays.toPay' : 'lateLeave.stays.toTake')} <Sar halalas={Math.abs(amount)} unit />
        </>
      )}
    </InlineMessage>
  );
}
