import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { CheckboxField, FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { Sar, useTripDays } from './TripParts';
import { AMOUNT_REFUSED, type AmountErrors, type AmountRefusal, type AmountValues, TEXT, amountStands, amountStays, checkTripAmount, paidOutside, typedAmount } from './tripModel';
import type { Trip } from './tripTypes';
import { tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';

/**
 * What HR says about the amount of a trip (T-0270): another amount than the policy gives, or that he got it outside payroll, and why. Once
 * it is approved with an amount only the second can still be said; one approved without an amount gets it here, once.
 */
export function SetTripAmountDialog({
  trip,
  onClose,
  onSaved,
}: {
  trip: Trip;
  /** `stale`: what is on the screen behind is out of date, or may be. */
  onClose: (stale: boolean) => void;
  onSaved: (trip: Trip) => void;
}) {
  const { t } = useTripsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const days = useTripDays();
  const before = typedAmount(trip);
  const proposal = trip.working?.total ?? null;
  const stays = amountStays(trip);
  const [values, setValues] = useState<AmountValues>({
    typed: before !== null || (proposal === null && !paidOutside(trip)),
    amount: before === null ? '' : sarInputValue(before),
    outside: paidOutside(trip),
    note: trip.amount_change?.note ?? '',
  });
  const [errors, setErrors] = useState<AmountErrors>({});
  const [refused, setRefused] = useState<AmountRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** An answer was lost, and the trip could not be read either: it may be saved. */
  const [doubt, setDoubt] = useState(false);
  const [saving, setSaving] = useState(false);
  const set = (change: Partial<AmountValues>, field?: keyof AmountErrors) => {
    setValues((prev) => ({ ...prev, ...change }));
    if (field) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };
  const needsNote = values.outside || (stays ? before !== null : values.typed);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const checked = checkTripAmount(values, trip);
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    setSaving(true);
    const outcome = await callApi(() => tripsApi.setAmount(client, trip.id, body));
    const unsure = !outcome.ok && isUnsure(outcome.failure);
    const now = unsure ? await callApi(() => tripsApi.get(client, trip.id)) : null;
    setSaving(false);
    if (outcome.ok || (now?.ok && amountStands(now.data, body))) {
      onSaved(outcome.ok ? outcome.data : now!.ok ? now!.data : trip);
      return false;
    }
    setDoubt(unsure && !now?.ok);
    if (unsure && !now?.ok) return false;
    const { details } = outcome.failure;
    const code = AMOUNT_REFUSED.find((known) => details.some((detail) => detail.code === known));
    if (code) {
      setRefused(code);
      return false;
    }
    const wrong: AmountErrors = {
      ...(details.some(({ field }) => field === 'amount') ? { amount: 'setAmount.wrong' } : {}),
      ...(details.some(({ field }) => field === 'note') ? { note: 'form.textHint' } : {}),
    };
    setErrors(wrong);
    if (wrong.amount || wrong.note) return true;
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('setAmount.title')}
      description={`${pick(trip.employee.full_name_ar, trip.employee.full_name_en)} · ${trip.city.name} · ${days(trip)}`}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={() => onClose(refused !== null || doubt)}
      onSubmit={submit}
      submitLabel={t('setAmount.save')}
      dismissLabel={refused ? t('withdraw.close') : undefined}
      hideSubmit={refused !== null}
    >
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`setAmount.refused.${refused}`)}
        </InlineMessage>
      ) : (
        <>
          {doubt ? (
            <InlineMessage tone="warning" role="alert">
              {t('setAmount.doubt')}
            </InlineMessage>
          ) : null}
          {stays ? (
            <p className="text-sm">
              {t('setAmount.stays')} <Sar halalas={trip.amount ?? 0} />
            </p>
          ) : (
            <>
              <InlineMessage tone="info">{t(trip.status === 'PENDING' ? 'setAmount.notApprover' : 'setAmount.once')}</InlineMessage>
              <fieldset className="flex flex-col gap-1">
                <legend className="mb-1 text-sm font-medium">{t('setAmount.choose')}</legend>
                {[false, true].map((typed) => (
                  <label key={String(typed)} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                    <input type="radio" name="typed" className="size-4 accent-primary" checked={values.typed === typed} onChange={() => set({ typed }, 'amount')} />
                    <span>
                      {t(typed ? 'setAmount.typed' : proposal === null ? 'setAmount.without' : 'setAmount.policy')} {!typed && proposal !== null ? <Sar halalas={proposal} /> : null}
                    </span>
                  </label>
                ))}
              </fieldset>
              {values.typed ? (
                <Field label={t('setAmount.amount')} required hint={t('setAmount.amountHint')} error={errors.amount ? t(errors.amount) : undefined}>
                  {(control) => <Input {...control} name="amount" dir="ltr" inputMode="decimal" autoComplete="off" value={values.amount} onChange={(event) => set({ amount: event.target.value }, 'amount')} />}
                </Field>
              ) : null}
            </>
          )}
          <CheckboxField name="paid_outside_run" label={t('setAmount.outside')} checked={values.outside} onChange={(outside) => set({ outside })} />
          <p className="text-xs text-muted-foreground">{t(values.outside ? 'setAmount.outsideOn' : 'setAmount.outsideOff')}</p>
          {needsNote ? (
            <Field label={t('setAmount.note')} required hint={t('setAmount.noteHint', TEXT)} error={errors.note ? t(errors.note, TEXT) : undefined}>
              {(control) => <Input {...control} name="note" autoComplete="off" maxLength={TEXT.max} value={values.note} onChange={(event) => set({ note: event.target.value }, 'note')} />}
            </Field>
          ) : trip.amount_change ? (
            <p className="text-sm">{t('setAmount.back')}</p>
          ) : null}
        </>
      )}
    </FormDialog>
  );
}
