import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, PayrollSkipItems } from '../payrollTypes';
import { reasonLength } from '../reopen/reopenModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SkipItemsList } from './SkipItems';
import { SKIP_REASON, type SkipRefusal, refusalClasses, skipReasonProblem, skipReasonRefused, skipRefusal, wagesDueAsked } from './skipModel';
import '@/modules/payroll/words/work';

/**
 * Skips the month of an open run that was never sent (T-0244 S5): no salary run for it, with a written reason. What
 * happens is said before anything is sent, and that the skipped month's wage is not added to the next run. The preview
 * (`skip-items`) shows what goes back to waiting and how many people have a wage due: then HR confirms that the wages
 * were paid outside this system (0105); the server may ask for it too, and the same reason is sent again with it.
 */
export function SkipRunDialog({
  run,
  onClose,
  onSkipped,
  onRefused,
}: {
  run: PayrollRun;
  onClose: () => void;
  onSkipped: (next: PayrollRun, released: PayrollSkipItems) => void;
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
  const preview = useApiLoad(() => payrollApi.skipItems(client, run.id), [client, run.id]);
  const shown = preview.state.status === 'ready' ? preview.state.data : null;
  /** People with a wage due, from the preview or from the server's 409. */
  const [askedCount, setAskedCount] = useState<number | null | undefined>(undefined);
  const dueCount = askedCount !== undefined ? askedCount : shown?.wages_due_count ?? 0;
  const asksPaidOutside = askedCount !== undefined || (shown?.wages_due_count ?? 0) > 0;
  const [paidOutside, setPaidOutside] = useState(false);
  const [paidMissing, setPaidMissing] = useState(false);
  const paidRef = useRef<HTMLDivElement>(null);
  const paidId = useId();
  const tickId = useId();

  useEffect(() => {
    if (refusal) refusalRef.current?.focus();
  }, [refusal]);

  async function submit(): Promise<boolean> {
    const problem = skipReasonProblem(reason);
    setReasonError(problem);
    const confirmMissing = asksPaidOutside && !paidOutside;
    setPaidMissing(confirmMissing);
    if (problem || confirmMissing) return true;
    setSaving(true);
    setFailure(null);
    const body = { reason: reason.trim(), ...(asksPaidOutside && paidOutside ? { wages_paid_outside: true } : {}) };
    const outcome = await callApi(() => payrollApi.skip(client, run.id, body));
    setSaving(false);
    if (outcome.ok) {
      onSkipped(outcome.data.run, outcome.data.released);
      return false;
    }
    const asked = wagesDueAsked(outcome.failure);
    if (asked) {
      // Calculated meanwhile, or the preview was not read: the count is said and the confirmation asked.
      setAskedCount(asked.count);
      setPaidOutside(false);
      requestAnimationFrame(() => paidRef.current?.focus());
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
              <p className="font-semibold">{t(`skip.note.${shown?.next_run_note ?? 'SKIPPED_WAGE_NOT_ADDED'}`, { defaultValue: t('skip.notAdded') })}</p>
            </InlineMessage>
          </section>
          {preview.state.status === 'loading' ? (
            <p className="text-sm text-muted-foreground" role="status">
              {t('skip.items.loading')}
            </p>
          ) : preview.state.status === 'failed' ? (
            <InlineMessage tone="warning">
              <p>{t('skip.items.failed')}</p>
              <Button type="button" variant="outline" size="sm" className="mt-2" onClick={preview.reload}>
                {t('skip.items.retry')}
              </Button>
            </InlineMessage>
          ) : shown ? (
            <SkipItemsList items={shown} mayClose={false} />
          ) : null}
          {asksPaidOutside ? (
            <div
              ref={paidRef}
              tabIndex={-1}
              role="group"
              aria-labelledby={paidId}
              className={`flex flex-col gap-2 ${refusalClasses}`}
            >
              <InlineMessage tone="warning">
                <p id={paidId} className="font-semibold" role={askedCount !== undefined ? 'alert' : undefined}>
                  {dueCount === null ? t('skip.paid.titleUnknown') : t('skip.paid.title', { count: dueCount })}
                </p>
                <p className="mt-1">{t('skip.paid.about')}</p>
              </InlineMessage>
              <CheckboxField
                name="wages_paid_outside"
                label={t('skip.paid.confirm')}
                checked={paidOutside}
                invalid={paidMissing}
                describedBy={paidMissing ? tickId : undefined}
                onChange={(next) => {
                  setPaidOutside(next);
                  setPaidMissing(false);
                }}
              />
              {paidMissing ? (
                <p id={tickId} role="alert" className="text-sm font-medium text-danger-fg">
                  {t('skip.paid.tick')}
                </p>
              ) : null}
            </div>
          ) : null}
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
