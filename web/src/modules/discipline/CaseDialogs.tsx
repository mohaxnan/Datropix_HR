import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { ANSWER_MAX, type AnswerErrors, type AnswerValues, CANCEL_MAX, CASE_SERVER_CODE, textError, validateAnswer } from './caseModel';
import { disciplineApi } from './disciplineApi';
import type { Objection, ObjectionOutcome } from './disciplineTypes';
import { Money } from './disciplineUi';
import { useDisciplineTranslation } from './useDisciplineTranslation';

export const textareaClasses =
  'min-h-24 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** A server failure → one of our message keys (403 self / recorder, 409 decided, 422 field codes), or null. */
export function caseFailureKey(failure: ApiFailure): string | null {
  const codes = [failure.code, ...failure.details.map((detail) => detail.code)];
  for (const code of codes) if (CASE_SERVER_CODE[code]) return CASE_SERVER_CODE[code]!;
  if (failure.code === 'CONFLICT') return 'obj.err.decided';
  return null;
}

const OUTCOMES: ObjectionOutcome[] = ['ACCEPTED', 'AMENDED', 'REJECTED'];

/**
 * Answer an objection (spec 09 §5): accept / reduce (money penalties only, new amount below the penalty) /
 * reject, with reasons the employee reads. The answer is final → a second press confirms it.
 */
export function AnswerObjectionDialog({
  objection,
  employeeName,
  canAmend,
  onClose,
  onDone,
}: {
  objection: Objection;
  employeeName: string;
  canAmend: boolean;
  onClose: () => void;
  /** `reload` = the server said it was already answered: just refresh. */
  onDone: (reload: boolean) => void;
}) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [values, setValues] = useState<AnswerValues>({ outcome: '', amount: '', reason: '' });
  const [errors, setErrors] = useState<AnswerErrors>({});
  const [confirming, setConfirming] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const set = (key: keyof AnswerValues, value: string) => {
    setConfirming(false);
    setValues((current) => ({ ...current, [key]: value }));
  };
  const amountMax = (objection.penalty_amount / 100).toFixed(2);

  async function submit() {
    const { errors: next, body } = validateAnswer(values, objection, { canAmend });
    setErrors(next);
    if (!body) return true;
    if (!confirming) {
      setConfirming(true);
      return false;
    }
    setSaving(true);
    setFailure(null);
    setProblem(null);
    const outcome = await callApi(() => disciplineApi.decideObjection(client, objection.id, body));
    setSaving(false);
    if (outcome.ok) {
      onDone(false);
      return false;
    }
    const key = caseFailureKey(outcome.failure);
    if (key === 'obj.err.decided') {
      setProblem(key);
      onDone(true);
      return false;
    }
    if (key === 'obj.err.notReduced') {
      setErrors({ amount: key });
      return true;
    }
    if (key) setProblem(key);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('obj.answerTitle', { name: employeeName })}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={confirming ? t('obj.confirmSubmit') : t('obj.submit')}
    >
      {problem ? (
        <InlineMessage tone="danger" role="alert">
          {t(problem)}
        </InlineMessage>
      ) : null}
      <div className="rounded-card bg-muted p-3 text-sm">
        <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('obj.text')}</h3>
        <p className="whitespace-pre-wrap break-words">{objection.text}</p>
        <p className="mt-2 text-xs text-muted-foreground">
          {t('obj.meta', { submitted: dates.instant(objection.submitted_at), due: dates.civil(objection.answer_due_on) })}
        </p>
      </div>
      <fieldset aria-invalid={errors.outcome ? true : undefined} className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">
          {t('obj.decision')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {OUTCOMES.filter((key) => key !== 'AMENDED' || canAmend).map((key) => (
          <label key={key} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="outcome" value={key} checked={values.outcome === key} onChange={() => set('outcome', key)} className="size-4 accent-primary" />
            {t(`obj.outcome.${key}`)}
          </label>
        ))}
        {errors.outcome ? <p className="text-xs font-medium text-danger-fg">{t(errors.outcome)}</p> : null}
      </fieldset>
      {values.outcome === 'AMENDED' ? (
        <Field label={t('obj.newAmount', { amount: amountMax })} required error={errors.amount ? t(errors.amount, { amount: amountMax }) : undefined}>
          {(control) => <Input {...control} name="amended_amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
        </Field>
      ) : null}
      <Field label={t('obj.reason')} hint={t('obj.reasonHint', { max: ANSWER_MAX })} required error={errors.reason ? t(errors.reason) : undefined}>
        {(control) => (
          <textarea {...control} name="reason" rows={4} maxLength={ANSWER_MAX} className={textareaClasses} value={values.reason} onChange={(event) => set('reason', event.target.value)} />
        )}
      </Field>
      {values.outcome !== 'REJECTED' && objection.penalty_amount > 0 ? (
        <p className="text-xs text-muted-foreground">
          {t('obj.refundHint')} (<Money halalas={objection.penalty_amount} unit />)
        </p>
      ) : null}
      {confirming ? (
        <InlineMessage tone="warning" role="alert">
          {t('obj.final')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

/** Cancel a case that waits: cancels its approval request with a reason. He is notified, unless nobody told him of it (`untold`). */
export function CancelViolationDialog({ requestId, untold, onClose, onDone }: { requestId: string; untold: boolean; onClose: () => void; onDone: () => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    const problem = textError(reason, CANCEL_MAX);
    setError(problem);
    if (problem) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => disciplineApi.cancelRequest(client, requestId, reason.trim()));
    setSaving(false);
    if (outcome.ok) onDone();
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('cancel.title')}
      description={t(untold ? 'cancel.confirmUntold' : 'cancel.confirm')}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('cancel.submit')}
      submitVariant="destructive"
    >
      <Field label={t('cancel.reason')} required error={error ? t(error) : undefined}>
        {(control) => (
          <textarea {...control} name="cancel_reason" rows={3} maxLength={CANCEL_MAX} className={textareaClasses} value={reason} onChange={(event) => setReason(event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}
