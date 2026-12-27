import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { holdsApi } from './holdsApi';
import {
  EMPTY_RELEASE,
  REASON,
  REFERENCE_MAX,
  type ReleaseErrors,
  type ReleaseMode,
  type ReleaseValues,
  type SalaryHold,
  type SalaryHoldMonth,
  type SalaryHoldRelease,
  type SalaryHoldReleasePreview,
  releaseBlockedKey,
  releaseServerErrors,
  totalOf,
  validateRelease,
} from './holdsModel';

export const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** Months with an amount each, and their total (`total` = the server's sum when it sends one). */
function MonthList({ months, label, total }: { months: ReadonlyArray<Pick<SalaryHoldMonth, 'month' | 'amount'>>; label: string; total?: number }) {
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
          <Sar halalas={total ?? totalOf(months)} unit />
        </li>
      ) : null}
    </ul>
  );
}

function Months({ title, months, total }: { title: string; months: ReadonlyArray<SalaryHoldMonth>; total?: number }) {
  return (
    <div>
      <p className="mb-1 font-medium">{title}</p>
      <MonthList months={months} label={title} total={total} />
    </div>
  );
}

/** The preview of the chosen mode, or null while the other mode's answer is still on the screen. */
const previewOf = (state: LoadState<SalaryHoldReleasePreview>, mode: ReleaseMode) =>
  state.status === 'ready' && state.data.mode === mode ? state.data : null;

/** What ending the hold now would do, as the server works it out (`previewSalaryHoldRelease`); nothing is changed. */
function Preview({ state, mode, holdFrom, onRetry }: { state: LoadState<SalaryHoldReleasePreview>; mode: ReleaseMode; holdFrom: string; onRetry: () => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (state.status === 'failed') {
    // A refusal the release would give too (ended meanwhile, his own salary, gone) is said as the release says it.
    const refused = releaseServerErrors(state.failure).whole;
    return refused ? (
      <InlineMessage tone="warning" role="status">
        {t(refused)}
      </InlineMessage>
    ) : (
      <div className="flex flex-wrap items-center gap-3">
        <InlineMessage tone="info" role="status">
          {t('holds.release.unread')}
        </InlineMessage>
        <Button type="button" variant="outline" size="sm" onClick={onRetry}>
          {t('holds.release.retry')}
        </Button>
      </div>
    );
  }
  const preview = previewOf(state, mode);
  if (!preview) return <LoadingState lines={2} label={t('holds.release.reading')} />;
  const nothing = preview.kept.length === 0 && preview.given_back.length === 0 && preview.recalculate.length === 0;
  return (
    <div className="flex flex-col gap-3 text-sm" data-release-preview={mode}>
      <p className="text-muted-foreground">{t('holds.release.asNow')}</p>
      {preview.blocked_by ? (
        <InlineMessage tone="warning" role="status">
          {t(releaseBlockedKey(preview.blocked_by.code), { month: monthLabel(preview.blocked_by.month) })}
        </InlineMessage>
      ) : null}
      {mode === 'STOP' ? (
        <>
          <p>
            {preview.to_month !== null && preview.to_month >= holdFrom
              ? t('holds.release.toMonth', { month: monthLabel(preview.to_month) })
              : t('holds.release.noneSent')}{' '}
            {t('holds.release.stopsFrom', { month: monthLabel(preview.stops_from) })}
          </p>
          {preview.kept.length > 0 ? <Months title={t('holds.release.staysHeld')} months={preview.kept} /> : null}
        </>
      ) : preview.given_back.length > 0 ? (
        <>
          <Months title={t('holds.release.willGiveBack')} months={preview.given_back} total={preview.given_back_total} />
          <p data-paid-in="">
            {preview.paid_in
              ? t('holds.release.paidIn', { month: monthLabel(preview.paid_in.month) })
              : t('holds.release.paidInNext')}
          </p>
        </>
      ) : preview.blocked_by ? null : (
        <p>{t('holds.release.noneToGiveBack')}</p>
      )}
      {preview.recalculate.length > 0 ? <Months title={t('holds.release.willRecalculate')} months={preview.recalculate} /> : null}
      {nothing && mode === 'STOP' ? <p className="text-muted-foreground">{t('holds.release.nothingHeld')}</p> : null}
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
  const preview = useApiLoad(() => holdsApi.releasePreview(client, employeeId, hold.id, values.mode), [client, employeeId, hold.id, values.mode]);
  // A held month sent and not locked (HELD_RUN_SENT), or a refusal the release would give too: it is not offered.
  const blocked =
    previewOf(preview.state, values.mode)?.blocked_by != null ||
    (preview.state.status === 'failed' && releaseServerErrors(preview.state.failure).whole !== null);
  const set = (part: Partial<ReleaseValues>) => {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([key]) => !(key in part))));
    setWhole(null);
  };
  const err = (key: keyof ReleaseValues) => (errors[key] ? t(errors[key]!, { ...REASON, max_reference: REFERENCE_MAX }) : undefined);

  async function submit() {
    const checked = validateRelease(values);
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    if (blocked) return false;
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
      submitDisabled={blocked}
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
      <Preview state={preview.state} mode={values.mode} holdFrom={hold.from_month} onRetry={preview.reload} />
    </FormDialog>
  );
}
