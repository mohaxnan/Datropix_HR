import { useEffect, useRef, useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { reasonLength } from '../reopen/reopenModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SKIP_REASON, type SkipRefusal, refusalClasses, skipReasonProblem, skipReasonRefused, skipRefusal } from './skipModel';

/**
 * Skips the month of an open run that was never sent (T-0244 S5): no salary run for it, with a written reason. What
 * happens is said before anything is sent, and that the skipped month's wage is not added to the next run.
 */
export function SkipRunDialog({
  run,
  onClose,
  onSkipped,
  onRefused,
}: {
  run: PayrollRun;
  onClose: () => void;
  onSkipped: (next: PayrollRun) => void;
  /** The run changed elsewhere (sent, skipped, gone, a later month created): the page reads it again. */
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState<'required' | 'short' | 'long' | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<SkipRefusal | null>(null);
  const refusalRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (refusal) refusalRef.current?.focus();
  }, [refusal]);

  async function submit(): Promise<boolean> {
    const problem = skipReasonProblem(reason);
    setReasonError(problem);
    if (problem) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.skip(client, run.id, { reason: reason.trim() }));
    setSaving(false);
    if (outcome.ok) {
      onSkipped(outcome.data);
      return false;
    }
    if (skipReasonRefused(outcome.failure)) {
      setReasonError(reasonLength(reason) > SKIP_REASON.max ? 'long' : 'short');
      return true;
    }
    const refused = skipRefusal(outcome.failure);
    if (refused) setRefusal(refused);
    else setFailure(outcome.failure);
    return false;
  }

  /** After a refusal the run on the page may be out of date: it is read again. */
  const close = refusal && refusal !== 'denied' ? onRefused : onClose;

  return (
    <FormDialog
      title={t('skip.title', { month: monthLabel(run.month) })}
      description={t('skip.about')}
      saving={saving}
      savingLabel={t('skip.saving')}
      failure={failure}
      hasErrors={false}
      onClose={close}
      onSubmit={submit}
      submitLabel={t('skip.confirm')}
      submitVariant="destructive"
      dismissLabel={refusal ? t('skip.close') : t('skip.keep')}
      hideSubmit={refusal !== null}
      stickyActions
    >
      {refusal ? (
        <div ref={refusalRef} tabIndex={-1} className={refusalClasses}>
          <InlineMessage tone="warning" role="alert">
            <p className="font-semibold">{t('skip.refusedTitle')}</p>
            <p className="mt-1">{t(`skip.refused.${refusal}`)}</p>
          </InlineMessage>
        </div>
      ) : (
        <>
          <section aria-label={t('skip.effects')} className="flex flex-col gap-3 text-sm">
            <dl className="flex flex-col gap-3 rounded-card border border-border bg-muted p-3">
              <div>
                <dt className="font-semibold">{t('skip.whenTitle')}</dt>
                <dd>{t('skip.whenText')}</dd>
              </div>
              <div>
                <dt className="font-semibold">{t('skip.whatHappens')}</dt>
                <dd>{t('skip.noRun')}</dd>
                <dd>{t('skip.payslipsGone')}</dd>
                <dd>{t('skip.loansMove')}</dd>
                <dd>{t('skip.heldWait')}</dd>
              </div>
              <div>
                <dt className="font-semibold">{t('skip.undoTitle')}</dt>
                <dd>{t('skip.undoText')}</dd>
              </div>
            </dl>
            <InlineMessage tone="warning">
              <p className="font-semibold">{t('skip.notAdded')}</p>
            </InlineMessage>
          </section>
          <ReasonField
            label={t('skip.reason')}
            hint={`${t('skip.reasonHint')} ${t('skip.reasonCount', { n: reasonLength(reason), max: SKIP_REASON.max })}`}
            error={reasonError ? t(`skip.reasonError.${reasonError}`, { min: SKIP_REASON.min, max: SKIP_REASON.max }) : undefined}
            value={reason}
            maxLength={SKIP_REASON.max}
            onChange={(next) => {
              setReason(next);
              setReasonError(null);
            }}
          />
        </>
      )}
    </FormDialog>
  );
}
