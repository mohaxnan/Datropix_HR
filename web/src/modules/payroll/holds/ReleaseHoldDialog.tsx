import { useEffect, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { holdsApi, loadHeldMonths } from './holdsApi';
import {
  EMPTY_RELEASE,
  type HeldMonth,
  REASON,
  REFERENCE_MAX,
  type ReleaseErrors,
  type ReleaseMode,
  type ReleaseValues,
  type SalaryHold,
  type SalaryHoldMonth,
  type SalaryHoldRelease,
  previewRelease,
  releaseServerErrors,
  totalOf,
  validateRelease,
} from './holdsModel';

export const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** Months with an amount each, and their total. */
function MonthList({ months, label }: { months: ReadonlyArray<Pick<SalaryHoldMonth, 'month' | 'amount'>>; label: string }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  return (
    <ul aria-label={label} className="flex flex-col gap-0.5 ps-1">
      {months.map((one) => (
        <li key={one.month} className="flex flex-wrap justify-between gap-x-4">
          <span>{monthLabel(one.month)}</span>
          <Sar halalas={one.amount} unit />
        </li>
      ))}
      {months.length > 1 ? (
        <li className="flex flex-wrap justify-between gap-x-4 border-t border-border pt-0.5 font-semibold">
          <span>{t('holds.release.total')}</span>
          <Sar halalas={totalOf(months)} unit />
        </li>
      ) : null}
    </ul>
  );
}

/** What the chosen release would do, read from his payslips as they are now; the server's answer is what counts. */
function Preview({ held, mode }: { held: CallOutcome<HeldMonth[] | null> | null; mode: ReleaseMode }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (held === null) return <LoadingState lines={2} label={t('holds.release.reading')} />;
  if (!held.ok || held.data === null) {
    return (
      <InlineMessage tone="info" role="status">
        {t('holds.release.unread')}
      </InlineMessage>
    );
  }
  const preview = previewRelease(held.data, mode);
  if (held.data.length === 0) return <p className="text-sm text-muted-foreground">{t('holds.release.nothingHeld')}</p>;
  return (
    <div className="flex flex-col gap-3 text-sm" data-release-preview={mode}>
      <p className="text-muted-foreground">{t('holds.release.asNow')}</p>
      {preview.blockedBy ? (
        <InlineMessage tone="warning" role="status">
          {t('holds.release.blocked', { month: monthLabel(preview.blockedBy.month) })}
        </InlineMessage>
      ) : null}
      {mode === 'GIVE_BACK' ? (
        preview.givenBack.length > 0 ? (
          <div>
            <p className="mb-1 font-medium">{t('holds.release.willGiveBack')}</p>
            <MonthList months={preview.givenBack} label={t('holds.release.willGiveBack')} />
          </div>
        ) : (
          <p>{t('holds.release.noneToGiveBack')}</p>
        )
      ) : preview.staysHeld.length > 0 ? (
        <div>
          <p className="mb-1 font-medium">{t('holds.release.staysHeld')}</p>
          <MonthList months={preview.staysHeld} label={t('holds.release.staysHeld')} />
        </div>
      ) : null}
      {preview.recalculated.length > 0 ? (
        <div>
          <p className="mb-1 font-medium">{t('holds.release.willRecalculate')}</p>
          <MonthList months={preview.recalculated} label={t('holds.release.willRecalculate')} />
        </div>
      ) : null}
    </div>
  );
}

/** The server's answer: the months given back as corrections and the open runs to calculate again. */
function ReleaseResult({ result }: { result: SalaryHoldRelease }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="flex flex-col gap-3 text-sm" data-release-result="">
      <InlineMessage tone="success" role="status">
        {t(result.hold.cancel_reference !== null ? 'holds.release.doneGiveBack' : 'holds.release.doneStop')}
      </InlineMessage>
      {result.given_back.length > 0 ? (
        <div>
          <p className="mb-1 font-medium">{t('holds.release.givenBack')}</p>
          <MonthList months={result.given_back} label={t('holds.release.givenBack')} />
          <p className="mt-1 text-muted-foreground">{t('holds.release.givenBackHint')}</p>
        </div>
      ) : result.hold.cancel_reference !== null ? (
        <p>{t('holds.release.noneGivenBack')}</p>
      ) : null}
      {result.recalculate.length > 0 ? (
        <div>
          <p className="mb-1 font-medium">{t('holds.release.recalculate')}</p>
          <MonthList months={result.recalculate} label={t('holds.release.recalculate')} />
          <p className="mt-1 text-muted-foreground">{t('holds.release.recalculateHint')}</p>
        </div>
      ) : null}
    </div>
  );
}

/**
 * Ends a court-order hold. "Stop" (the default) only stops it: what sent or locked months kept stays for the court.
 * "The order was cancelled" gives the locked months back, and needs the reference of the cancelling document.
 * `onClose(mode)` once the hold has ended, `onClose(null)` when nothing was sent.
 */
export function ReleaseHoldDialog({ employeeId, hold, onClose }: { employeeId: string; hold: SalaryHold; onClose: (ended: ReleaseMode | null) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<ReleaseValues>(EMPTY_RELEASE);
  const [errors, setErrors] = useState<ReleaseErrors>({});
  const [whole, setWhole] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [result, setResult] = useState<SalaryHoldRelease | null>(null);
  const [held, setHeld] = useState<CallOutcome<HeldMonth[] | null> | null>(null);
  const set = (part: Partial<ReleaseValues>) => {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([key]) => !(key in part))));
    setWhole(null);
  };
  const err = (key: keyof ReleaseValues) => (errors[key] ? t(errors[key]!, { ...REASON, max_reference: REFERENCE_MAX }) : undefined);

  useEffect(() => {
    let live = true;
    void loadHeldMonths(client, employeeId, hold.from_month).then((outcome) => live && setHeld(outcome));
    return () => {
      live = false;
    };
  }, [client, employeeId, hold.from_month]);

  async function submit() {
    const checked = validateRelease(values);
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    setWhole(null);
    const outcome = await callApi(() => holdsApi.release(client, employeeId, hold.id, body));
    setSaving(false);
    if (outcome.ok) {
      setResult(outcome.data);
      return false;
    }
    const refused = releaseServerErrors(outcome.failure);
    setErrors(refused.errors);
    setWhole(refused.whole);
    const named = Object.keys(refused.errors).length > 0;
    if (!named && !refused.whole) setFailure(outcome.failure);
    return named;
  }

  if (result) {
    return (
      <FormDialog
        title={t('holds.release.title')}
        saving={false}
        failure={null}
        hasErrors={false}
        onClose={() => onClose(result.hold.cancel_reference !== null ? 'GIVE_BACK' : 'STOP')}
        onSubmit={() => false}
        hideSubmit
        dismissLabel={t('holds.release.close')}
      >
        <ReleaseResult result={result} />
      </FormDialog>
    );
  }

  return (
    <FormDialog
      title={t('holds.release.title')}
      description={t('holds.release.lead', { reference: hold.document_reference })}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={() => onClose(null)}
      onSubmit={submit}
      submitLabel={t(values.mode === 'GIVE_BACK' ? 'holds.release.saveGiveBack' : 'holds.release.saveStop')}
      submitVariant={values.mode === 'GIVE_BACK' ? 'destructive' : 'default'}
      stickyActions
    >
      {whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(whole)}
        </InlineMessage>
      ) : null}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('holds.release.how')}</legend>
        {(['STOP', 'GIVE_BACK'] as const).map((mode) => (
          <label key={mode} className="flex items-start gap-2 rounded-card border border-border p-3 text-sm has-checked:border-primary">
            <input
              type="radio"
              name="release-mode"
              className="mt-0.5 size-4 shrink-0 accent-primary"
              checked={values.mode === mode}
              onChange={() => set({ mode, cancel_reference: '' })}
            />
            <span>
              <span className="font-medium">{t(`holds.release.mode.${mode}`)}</span>
              <span className="block text-muted-foreground">{t(`holds.release.modeHint.${mode}`)}</span>
            </span>
          </label>
        ))}
      </fieldset>
      {values.mode === 'GIVE_BACK' ? (
        <Field label={t('holds.release.cancelReference')} hint={t('holds.release.cancelReferenceHint')} required error={err('cancel_reference')}>
          {(control) => (
            <Input {...control} maxLength={REFERENCE_MAX} value={values.cancel_reference} onChange={({ target }) => set({ cancel_reference: target.value })} />
          )}
        </Field>
      ) : null}
      <Field label={t('holds.release.reason')} hint={t(values.mode === 'GIVE_BACK' ? 'holds.release.reasonHintGiveBack' : 'holds.reasonHint', REASON)} required error={err('reason')}>
        {(control) => (
          <textarea {...control} className={textareaClasses} rows={3} maxLength={REASON.max} value={values.reason} onChange={({ target }) => set({ reason: target.value })} />
        )}
      </Field>
      <Preview held={held} mode={values.mode} />
    </FormDialog>
  );
}
