import { useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollSkipItem, PayrollSkipItemOutcome, PayrollSkipItems } from '../payrollTypes';
import { Sar, moneyClasses, tdClasses, thClasses } from '../payrollUi';
import { reasonLength } from '../reopen/reopenModel';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type CloseRefusal, SKIP_REASON, closeRefusal, refusalClasses, skipItemState, skipReasonProblem, skipReasonRefused } from './skipModel';

const OUTCOMES: readonly PayrollSkipItemOutcome[] = ['SETTLED_OUTSIDE', 'CANCELLED'];
/** A moved loan installment is only settled outside: that one installment, never the rest of the loan (q828-9). */
const LOAN_OUTCOMES: readonly PayrollSkipItemOutcome[] = ['SETTLED_OUTSIDE'];

/**
 * What a skipped month gives back to waiting (T-0244 S5 safeguards): totals per kind, then one row per item with what
 * happens to it. Before the skip it is a preview (nothing can be closed yet); after it, HR closes a penalty, an unpaid
 * suspension or a custody charge as settled outside this system or cancelled, and a moved loan installment as settled
 * outside only (that month's installment), so the next run does not take it again.
 */
export function SkipItemsList({
  items,
  mayClose,
  onClosed,
  onStale,
}: {
  items: PayrollSkipItems;
  /** `payroll.run.manage`, on a skipped run. */
  mayClose: boolean;
  onClosed?: (item: PayrollSkipItem) => void;
  /** The list may be out of date: read it again. */
  onStale?: () => void;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const headingId = useId();
  const [closing, setClosing] = useState<PayrollSkipItem | null>(null);
  const preview = items.status !== 'SKIPPED';

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2 text-sm">
      <h3 id={headingId} className="font-semibold">
        {t(preview ? 'skip.items.previewTitle' : 'skip.items.title')}
      </h3>
      {items.items.length === 0 ? (
        <p className="text-muted-foreground">{t('skip.items.empty')}</p>
      ) : (
        <>
          <ul className="flex flex-col gap-1">
            {items.totals.map((total) => (
              <li key={total.kind}>
                {t(`skip.items.kind.${total.kind}`)}: {t('skip.items.count', { count: total.count })} ·{' '}
                <Sar halalas={total.amount} unit />
              </li>
            ))}
          </ul>
          <div className="overflow-x-auto rounded-card border border-border">
            <table className="w-full text-sm">
              <caption className="sr-only">{t(preview ? 'skip.items.previewTitle' : 'skip.items.title')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('skip.items.employee')}</th>
                  <th scope="col" className={thClasses}>{t('skip.items.what')}</th>
                  <th scope="col" className={moneyClasses}><RiyalText>{t('skip.items.amount')}</RiyalText></th>
                  <th scope="col" className={thClasses}>{t('skip.items.next')}</th>
                </tr>
              </thead>
              <tbody>
                {items.items.map((item, index) => {
                  const state = skipItemState(item);
                  return (
                    <tr key={item.id ?? `${item.kind}-${item.item_id}-${index}`} className="border-t border-border">
                      <th scope="row" className={`${thClasses} font-normal`}>
                        {pick(item.employee.full_name_ar, item.employee.full_name_en)} ({item.employee.employee_code})
                      </th>
                      <td className={tdClasses}>{t(`skip.items.kind.${item.kind}`)}</td>
                      <td className={moneyClasses}>
                        <Sar halalas={item.amount} />
                      </td>
                      <td className={tdClasses}>
                        <span className="block">{t(`skip.items.state.${state}`)}</span>
                        {item.outcome_reason ? (
                          <span className="block text-xs text-muted-foreground" dir="auto">
                            {item.outcome_reason}
                          </span>
                        ) : null}
                        {state === 'attendance' ? (
                          <Link
                            href={PAYROLL_PATHS.openDifferences(item.employee.id)}
                            className="text-primary underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center"
                          >
                            {t('skip.items.openDifferences')}
                          </Link>
                        ) : null}
                        {mayClose && item.closable && item.id ? (
                          <Button type="button" variant="outline" size="sm" className="mt-1" onClick={() => setClosing(item)}>
                            {t('skip.items.close')}
                            <span className="sr-only">
                              {' '}
                              {t(`skip.items.kind.${item.kind}`)}, {pick(item.employee.full_name_ar, item.employee.full_name_en)}
                            </span>
                          </Button>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </>
      )}
      {preview && items.items.some(({ kind }) => kind !== 'ATTENDANCE_DIFFERENCE') ? (
        <p className="text-muted-foreground">{t('skip.items.closeLater')}</p>
      ) : null}
      {closing ? (
        <CloseSkipItemDialog
          runId={items.run_id}
          item={closing}
          onClose={() => setClosing(null)}
          onClosed={(next) => {
            setClosing(null);
            onClosed?.(next);
          }}
          onRefused={() => {
            setClosing(null);
            onStale?.();
          }}
        />
      ) : null}
    </section>
  );
}

/** Closes one item: settled outside this system, or cancelled (not a loan installment), with a reason (10-300 characters). */
function CloseSkipItemDialog({
  runId,
  item,
  onClose,
  onClosed,
  onRefused,
}: {
  runId: string;
  item: PayrollSkipItem;
  onClose: () => void;
  onClosed: (next: PayrollSkipItem) => void;
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const [outcome, setOutcome] = useState<PayrollSkipItemOutcome | null>(null);
  const [outcomeMissing, setOutcomeMissing] = useState(false);
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState<'required' | 'short' | 'long' | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<{ refusal: CloseRefusal; month: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const refusalRef = useRef<HTMLDivElement>(null);
  const legendId = useId();
  const loan = item.kind === 'LOAN_INSTALLMENT';
  const options = loan ? LOAN_OUTCOMES : OUTCOMES;

  useEffect(() => {
    if (refusal) refusalRef.current?.focus();
  }, [refusal]);

  async function submit(): Promise<boolean> {
    const problem = skipReasonProblem(reason);
    setReasonError(problem);
    setOutcomeMissing(outcome === null);
    if (problem || outcome === null) return true;
    setSaving(true);
    setFailure(null);
    setBusy(false);
    const result = await callApi(() => payrollApi.closeSkipItem(client, runId, item.id!, { outcome, reason: reason.trim() }));
    setSaving(false);
    if (result.ok) {
      onClosed(result.data);
      return false;
    }
    if (skipReasonRefused(result.failure)) {
      setReasonError(reasonLength(reason) > SKIP_REASON.max ? 'long' : 'short');
      return true;
    }
    const refused = closeRefusal(result.failure);
    // PAYROLL_BUSY: a calculation is running; the same form may be sent again in a moment.
    if (refused?.refusal === 'payrollBusy') setBusy(true);
    else if (refused) setRefusal(refused);
    else setFailure(result.failure);
    return false;
  }

  const who = pick(item.employee.full_name_ar, item.employee.full_name_en);

  return (
    <FormDialog
      title={t('skip.items.closeTitle', { what: t(`skip.items.kind.${item.kind}`), who })}
      description={t('skip.items.closeAbout')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={refusal && refusal.refusal !== 'denied' ? onRefused : onClose}
      onSubmit={submit}
      submitLabel={t('skip.items.closeConfirm')}
      submitVariant="destructive"
      dismissLabel={refusal ? t('skip.close') : t('skip.items.closeKeep')}
      hideSubmit={refusal !== null}
    >
      {refusal ? (
        <div ref={refusalRef} tabIndex={-1} className={refusalClasses}>
          <InlineMessage tone="warning" role="alert">
            <p className="font-semibold">{t('skip.items.refusedTitle')}</p>
            <p className="mt-1">
              {t(`skip.items.refused.${refusal.refusal}`, {
                month: refusal.month ? monthLabel(refusal.month) : t('skip.items.laterMonth'),
              })}
            </p>
          </InlineMessage>
        </div>
      ) : (
        <>
          {busy ? (
            <InlineMessage tone="warning" role="alert">
              {t('skip.items.refused.payrollBusy')}
            </InlineMessage>
          ) : null}
          <fieldset className="flex flex-col gap-2" aria-labelledby={legendId} aria-invalid={outcomeMissing || undefined}>
            <legend id={legendId} className="mb-1 text-sm font-medium">
              {t('skip.items.how')}
            </legend>
            {options.map((option) => (
              <label key={option} className="flex items-start gap-2 rounded-card border border-border p-3 text-sm has-checked:border-primary">
                <input
                  type="radio"
                  name="skip-item-outcome"
                  className="mt-0.5 size-4 shrink-0 accent-primary"
                  checked={outcome === option}
                  aria-invalid={outcomeMissing || undefined}
                  onChange={() => {
                    setOutcome(option);
                    setOutcomeMissing(false);
                  }}
                />
                <span>
                  <span className="font-medium">{loan ? t('skip.items.loanOutcome') : t(`skip.items.outcome.${option}`)}</span>
                  <span className="block text-muted-foreground">
                    {loan ? t('skip.items.loanOutcomeHint') : t(`skip.items.outcomeHint.${option}`)}
                  </span>
                </span>
              </label>
            ))}
            {outcomeMissing ? (
              <InlineMessage tone="danger" role="alert">
                {t('skip.items.pick')}
              </InlineMessage>
            ) : null}
          </fieldset>
          <InlineMessage tone="warning">{t('skip.items.closeFinal')}</InlineMessage>
          <ReasonField
            label={t('skip.items.reason')}
            hint={t('skip.reasonCount', { n: reasonLength(reason), max: SKIP_REASON.max })}
            error={reasonError ? t(`skip.items.reasonError.${reasonError}`, { min: SKIP_REASON.min, max: SKIP_REASON.max }) : undefined}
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
