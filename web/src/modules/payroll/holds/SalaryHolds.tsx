import { LandmarkIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { holdsApi } from './holdsApi';
import { DEBT_KINDS, type HoldErrors, type HoldValues, REASON, REFERENCE_MAX, type SalaryHold, emptyHold, holdServerErrors, validateHold } from './holdsModel';
import { ReleaseHoldDialog, textareaClasses } from './ReleaseHoldDialog';

/** Holds a part of his salary from a month on, as a court document orders. The company never does it by itself. */
export function HoldDialog({ employeeId, name, month, onClose, onSaved }: { employeeId: string; name: string; /** The month to start with (`YYYY-MM`), of the run it is opened from; this month without it. */ month?: string; onClose: () => void; onSaved: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const debtError = useId();
  const [values, setValues] = useState<HoldValues>(() => emptyHold(month ?? today.slice(0, 7)));
  const [errors, setErrors] = useState<HoldErrors>({});
  const [whole, setWhole] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = (part: Partial<HoldValues>) => {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([key]) => !(key in part))));
  };
  const err = (key: keyof HoldValues) => (errors[key] ? t(errors[key]!, { ...REASON, max_reference: REFERENCE_MAX }) : undefined);

  async function submit() {
    const checked = validateHold(values);
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    setWhole(null);
    const outcome = await callApi(() => holdsApi.hold(client, employeeId, body));
    setSaving(false);
    if (outcome.ok) {
      onSaved();
      return false;
    }
    const refused = holdServerErrors(outcome.failure);
    setErrors(refused.errors);
    setWhole(refused.whole);
    const named = Object.keys(refused.errors).length > 0;
    if (!named && !refused.whole) setFailure(outcome.failure);
    return named;
  }

  return (
    <FormDialog
      title={t('holds.title', { name })}
      description={t('holds.lead')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('holds.save')}
      stickyActions
    >
      {whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(whole)}
        </InlineMessage>
      ) : null}
      <Field label={t('holds.reference')} hint={t('holds.referenceHint')} required error={err('reference')}>
        {(control) => <Input {...control} maxLength={REFERENCE_MAX} value={values.reference} onChange={({ target }) => set({ reference: target.value })} />}
      </Field>
      <fieldset className="flex flex-col gap-1" aria-describedby={errors.debt_kind ? debtError : undefined}>
        <legend className="mb-1 text-sm font-medium">
          {t('holds.debtKind')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {DEBT_KINDS.map((kind) => (
          <label key={kind} className="flex min-h-(--control-height) items-start gap-2 py-1 text-sm">
            <input
              type="radio"
              name="hold-debt-kind"
              className="mt-0.5 size-4 shrink-0 accent-primary"
              checked={values.debt_kind === kind}
              aria-invalid={errors.debt_kind ? true : undefined}
              onChange={() => set({ debt_kind: kind })}
            />
            <span>
              <span className="font-medium">{t(`holds.debt.${kind}`)}</span>
              <span className="block text-muted-foreground">{t(`holds.debtCap.${kind}`)}</span>
            </span>
          </label>
        ))}
        {errors.debt_kind ? (
          <p id={debtError} className="text-xs font-medium text-danger-fg">
            {err('debt_kind')}
          </p>
        ) : null}
      </fieldset>
      <Field label={t('holds.fromMonth')} hint={t('holds.fromMonthHint')} required error={err('from_month')}>
        {(control) => <Input {...control} type="month" value={values.from_month} onChange={({ target }) => set({ from_month: target.value })} />}
      </Field>
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('holds.order')}</legend>
        {(['SHARE', 'AMOUNT'] as const).map((unit) => (
          <label key={unit} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="hold-unit" className="size-4 accent-primary" checked={values.unit === unit} onChange={() => set({ unit, share: '', amount: '' })} />
            {t(`holds.unit.${unit}`)}
          </label>
        ))}
      </fieldset>
      {values.unit === 'SHARE' ? (
        <Field label={t('holds.share')} hint={t('holds.shareHint')} required error={err('share')}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.share} onChange={({ target }) => set({ share: target.value })} />}
        </Field>
      ) : (
        <Field label={t('holds.amount')} hint={t('holds.amountHint')} required error={err('amount')}>
          {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.amount} onChange={({ target }) => set({ amount: target.value })} />}
        </Field>
      )}
      <Field label={t('holds.reason')} hint={t('holds.reasonHint', REASON)} required error={err('reason')}>
        {(control) => (
          <textarea {...control} className={textareaClasses} rows={3} maxLength={REASON.max} value={values.reason} onChange={({ target }) => set({ reason: target.value })} />
        )}
      </Field>
      <InlineMessage tone="info">
        <ul className="flex list-disc flex-col gap-1 ps-5">
          <li>{t('holds.effect.part')}</li>
          <li>{t('holds.effect.limit')}</li>
          <li>{t('holds.effect.release')}</li>
        </ul>
      </InlineMessage>
    </FormDialog>
  );
}

/** "25% of the wage due" or "SAR 1,500.00 a month": what the document orders. */
export function HoldOrder({ hold }: { hold: Pick<SalaryHold, 'share_bp' | 'month_amount'> }) {
  const { t } = usePayrollTranslation();
  if (hold.month_amount !== null) {
    return (
      <>
        <Sar halalas={hold.month_amount} unit /> {t('holds.aMonth')}
      </>
    );
  }
  return <>{t('holds.shareOf', { share: (hold.share_bp ?? 0) / 100 })}</>;
}

function HoldState({ hold }: { hold: SalaryHold }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  if (hold.released_at === null) return <p className="font-medium">{t('holds.state.held', { month: monthLabel(hold.from_month) })}</p>;
  const when = dates.instant(hold.released_at);
  return (
    <p className="text-muted-foreground">
      {hold.cancel_reference !== null
        ? t('holds.state.cancelled', { date: when, reference: hold.cancel_reference })
        : hold.to_month !== null && hold.to_month >= hold.from_month
          ? t('holds.state.stopped', { date: when, from: monthLabel(hold.from_month), to: monthLabel(hold.to_month) })
          : t('holds.state.stoppedBefore', { date: when })}
    </p>
  );
}

/** In the employee's Pay tab: his court-order holds, the released ones too. Recording and releasing need payroll.run.manage. */
export function SalaryHoldsSection({ employeeId, name }: { employeeId: string; name: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const heading = useId();
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  const { state, reload } = useApiLoad(() => holdsApi.list(client, employeeId), [client, employeeId]);
  const [adding, setAdding] = useState(false);
  const [releasing, setReleasing] = useState<SalaryHold | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Without the right to read payroll the server says 403: nothing of it is shown.
  if (state.status === 'failed' && state.failure.kind === 'denied') return null;
  const items = state.status === 'ready' ? state.data.items : [];
  const open = items.some((item) => item.released_at === null);

  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id={heading} className="text-base font-semibold">
          {t('holds.section')}
        </h2>
        {mayManage && state.status === 'ready' && !open ? (
          <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setAdding(true)}>
            <LandmarkIcon aria-hidden="true" />
            {t('holds.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      <p className="text-sm text-muted-foreground">{t('holds.sectionHint')}</p>
      {state.status === 'loading' ? <LoadingState lines={2} label={t('holds.loading')} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && items.length === 0 ? <p className="text-sm">{t('holds.none')}</p> : null}
      {items.length > 0 ? (
        <ul className="divide-y divide-border rounded-card border border-border bg-card">
          {items.map((item) => (
            <li key={item.id} data-hold={item.id} className="flex flex-wrap items-start justify-between gap-3 p-4 text-sm">
              <div className="flex min-w-0 flex-col gap-0.5">
                <p className="font-semibold wrap-anywhere">{t('holds.number', { reference: item.document_reference })}</p>
                <p>
                  {t(`holds.debt.${item.debt_kind}`)} · <HoldOrder hold={item} />
                </p>
                <HoldState hold={item} />
                <p className="text-muted-foreground wrap-anywhere">{t('holds.why', { reason: item.reason })}</p>
                <p className="text-muted-foreground">
                  {t(item.created_by ? 'holds.recordedBy' : 'holds.recorded', {
                    name: item.created_by ? pick(item.created_by.full_name_ar, item.created_by.full_name_en) : '',
                    date: dates.instant(item.created_at),
                  })}
                </p>
              </div>
              {mayManage && item.released_at === null ? (
                <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setReleasing(item)}>
                  {t('holds.release.open')}
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {adding ? (
        <HoldDialog
          employeeId={employeeId}
          name={name}
          onClose={() => setAdding(false)}
          onSaved={() => {
            setAdding(false);
            setNotice(t('holds.saved'));
            reload();
          }}
        />
      ) : null}
      {releasing ? (
        <ReleaseHoldDialog
          employeeId={employeeId}
          hold={releasing}
          onClose={(ended) => {
            setReleasing(null);
            if (ended) {
              setNotice(t(ended === 'GIVE_BACK' ? 'holds.release.doneNoticeGiveBack' : 'holds.release.doneNoticeStop'));
              reload();
            }
          }}
        />
      ) : null}
    </section>
  );
}
