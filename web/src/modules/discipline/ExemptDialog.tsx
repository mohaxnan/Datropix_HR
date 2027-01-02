import { useId, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { textareaClasses } from './CaseDialogs';
import { disciplineApi } from './disciplineApi';
import { takesMoney } from './disciplineModel';
import type { TakenMoney, Violation, ViolationExemption } from './disciplineTypes';
import { EXEMPT_REASON_MAX, EXEMPT_REASON_MIN, exemptReasonError, exemptRefusal } from './exemptModel';
import { NO_LOG_FILTERS, logQuery } from './logModel';
import { useDisciplineTranslation } from './useDisciplineTranslation';

const CHOICES: readonly TakenMoney[] = ['KEEP', 'REFUND'];

/**
 * Exempts somebody from an approved penalty (T-0299). What payroll has already taken is asked about in so many words:
 * it stays taken or the next run pays it back, and neither is chosen for him. The amount is the server's; when it
 * changed meanwhile, it is read again and asked again.
 */
export function ExemptDialog({
  violation,
  employeeName,
  takenAmount,
  onClose,
  onDone,
}: {
  violation: Violation;
  employeeName: string;
  /** `exempt_taken_amount` of the log. */
  takenAmount: number;
  onClose: () => void;
  /** The exemption, or why it is no longer possible (a message key). */
  onDone: (done: { exemption: ViolationExemption } | { refusal: string }) => void;
}) {
  const { t, i18n } = useDisciplineTranslation();
  const client = useApiClient();
  const errorId = useId();
  const [taken, setTaken] = useState(takenAmount);
  const [choice, setChoice] = useState<TakenMoney | null>(null);
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ reason?: string; choice?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const money = takesMoney(violation.penalty.kind) && violation.deduction_amount > 0;
  const rest = violation.effective_amount - violation.deducted_amount;

  /** The server finds more or less taken than this dialog says. */
  async function readAgain() {
    const fresh = await callApi(() => disciplineApi.logEntry(client, violation.id, logQuery(NO_LOG_FILTERS, currentLocale(i18n))));
    setChoice(null);
    if (!fresh.ok) return setFailure(fresh.failure);
    if (!fresh.data.can_exempt) return onDone({ refusal: 'exempt.err.changed' });
    setTaken(fresh.data.exempt_taken_amount);
    setProblem(fresh.data.exempt_taken_amount > 0 ? 'exempt.err.takenNow' : 'exempt.err.takenNoMore');
  }

  async function submit() {
    const next = { reason: exemptReasonError(reason) ?? undefined, choice: taken > 0 && !choice ? 'exempt.err.choose' : undefined };
    setErrors(next);
    if (next.reason || next.choice) return true;
    setSaving(true);
    setFailure(null);
    setProblem(null);
    const outcome = await callApi(() => disciplineApi.exempt(client, violation.id, { reason: reason.trim(), ...(taken > 0 ? { taken_money: choice } : {}) }));
    if (!outcome.ok && outcome.failure.details.some(({ field }) => field === 'taken_money')) {
      await readAgain();
      setSaving(false);
      return false;
    }
    setSaving(false);
    if (outcome.ok) {
      onDone({ exemption: outcome.data });
      return false;
    }
    const refusal = exemptRefusal(outcome.failure);
    if (!refusal) setFailure(outcome.failure);
    else if (refusal.final) onDone({ refusal: refusal.key });
    else if (refusal.key === 'exempt.err.reason') setErrors({ reason: refusal.key });
    else setProblem(refusal.key);
    return refusal?.key === 'exempt.err.reason';
  }

  return (
    <FormDialog
      title={t('exempt.title', { name: employeeName })}
      description={t('exempt.hint')}
      saving={saving}
      failure={failure}
      hasErrors={!!errors.reason || !!errors.choice}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('exempt.submit')}
    >
      {problem ? (
        <InlineMessage tone="warning" role="alert">
          {t(problem, { amount: formatSar(taken) })}
        </InlineMessage>
      ) : null}
      {money && taken === 0 ? <p className="text-sm">{t(violation.deduction_status === 'IN_PAYROLL' ? 'exempt.inRun' : 'exempt.notTaken')}</p> : null}
      {taken > 0 ? (
        <fieldset aria-invalid={errors.choice ? true : undefined} aria-describedby={errors.choice ? errorId : undefined} className="flex flex-col gap-2">
          <legend className="mb-1 text-sm font-medium">
            {t('exempt.question', { amount: formatSar(taken) })}
            <span aria-hidden="true" className="text-danger-fg">
              {' '}*
            </span>
          </legend>
          {CHOICES.map((key) => (
            <label key={key} className="flex min-h-(--control-height) items-start gap-2 text-sm">
              <input
                type="radio"
                name="taken_money"
                value={key}
                checked={choice === key}
                aria-invalid={errors.choice ? true : undefined}
                onChange={() => {
                  setChoice(key);
                  setErrors((current) => ({ ...current, choice: undefined }));
                }}
                className="mt-1 size-4 shrink-0 accent-primary"
              />
              <span>
                {t(`exempt.choice.${key}`)}
                <span className="block text-xs text-muted-foreground">{t(`exempt.choiceHint.${key}`, { amount: formatSar(taken) })}</span>
              </span>
            </label>
          ))}
          {errors.choice ? (
            <p id={errorId} className="text-xs font-medium text-danger-fg">
              {t(errors.choice)}
            </p>
          ) : null}
          {rest > 0 ? <p className="text-sm">{t('exempt.rest', { amount: formatSar(rest) })}</p> : null}
        </fieldset>
      ) : null}
      <Field
        label={t('exempt.reason')}
        hint={t('exempt.reasonHint', { min: EXEMPT_REASON_MIN, max: EXEMPT_REASON_MAX })}
        required
        error={errors.reason ? t(errors.reason, { min: EXEMPT_REASON_MIN, max: EXEMPT_REASON_MAX }) : undefined}
      >
        {(control) => (
          <textarea {...control} name="exempt_reason" rows={3} maxLength={EXEMPT_REASON_MAX} className={textareaClasses} value={reason} onChange={(event) => setReason(event.target.value)} />
        )}
      </Field>
    </FormDialog>
  );
}
